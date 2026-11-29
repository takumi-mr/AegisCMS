use super::config::LoginRateLimitConfig;
use aegis_core::{CacheBackend, Result};
use jiff::Timestamp;
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// ロックの単位
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockScope {
    Username,
    Ip,
}

impl LockScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Username => "username",
            Self::Ip => "ip",
        }
    }
}

/// ログインがロックされている状態
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginLockout {
    pub scope: LockScope,
    /// ロック解除までの秒数（`Retry-After` に使う）
    pub retry_after_secs: u64,
}

/// `POST /api/v1/auth/session` のログイン失敗をユーザー名・クライアント IP 単位で数え、
/// 上限に達したら一定時間ログインを拒否する。
///
/// キャッシュには次のキーを置く（`{id}` はユーザー名なら小文字化した名前の SHA-256、IP はそのまま）:
/// - `login:fail:{scope}:{id}`: 失敗回数。最初の失敗から `window_secs` で消える
/// - `login:lock:{scope}:{id}`: ロック解除時刻（UNIX 秒）。`lockout_secs` で消える
/// - `login:attempt:username:{id}`: 検証を始めた回数（[`begin_attempt`](Self::begin_attempt)）。成功で消える
pub struct LoginRateLimiter {
    cache: Arc<dyn CacheBackend>,
    config: LoginRateLimitConfig,
}

impl LoginRateLimiter {
    pub fn new(cache: Arc<dyn CacheBackend>, config: LoginRateLimitConfig) -> Self {
        Self { cache, config }
    }

    /// 有効な (単位, キャッシュキー用 ID, 失敗回数の上限) の一覧
    fn scopes(&self, username: &str, ip: Option<&str>) -> Vec<(LockScope, String, u64)> {
        self.scopes_with_max_ip(username, ip, self.config.max_failures_per_ip)
    }

    fn scopes_with_max_ip(
        &self,
        username: &str,
        ip: Option<&str>,
        max_failures_per_ip: u64,
    ) -> Vec<(LockScope, String, u64)> {
        if !self.config.enabled {
            return Vec::new();
        }
        let mut scopes = Vec::new();
        if self.config.max_failures_per_user > 0 {
            // DB によってはユーザー名の大文字・小文字を区別しないため、区別せずに数える
            let digest = Sha256::digest(username.to_ascii_lowercase().as_bytes());
            scopes.push((
                LockScope::Username,
                hex::encode(digest),
                self.config.max_failures_per_user,
            ));
        }
        if let (Some(ip), true) = (ip, max_failures_per_ip > 0) {
            scopes.push((LockScope::Ip, ip.to_string(), max_failures_per_ip));
        }
        scopes
    }

    fn fail_key(scope: LockScope, id: &str) -> String {
        format!("login:fail:{}:{}", scope.as_str(), id)
    }

    fn attempt_key(scope: LockScope, id: &str) -> String {
        format!("login:attempt:{}:{}", scope.as_str(), id)
    }

    /// 資格情報を検証する前に呼ぶ。ロック中ならそのロックを返す。ロックされていなければ、検証の**前に**
    /// ユーザー名ごとの試行を 1 回数え、上限（`max_failures_per_user`）を超えたらロックをかけて返す。
    ///
    /// 失敗の回数（[`record_failure`](Self::record_failure)）は検証が終わってから数えるので、それだけだと
    /// 同時に何本も送られた試行が、最初の失敗が数えられる前にすべて検証まで進んでしまう。試行を先に数えて、
    /// 同時に送っても上限の回数までしか検証させない。成功したら [`record_success`](Self::record_success) で
    /// 数え直す（成功したログインは試行の回数に残らない）。IP ごとの試行は数えない（同じ IP から大勢が
    /// 正しくログインする環境で、成功まで数えて締め出さないため。IP は失敗の回数だけで制限する）
    pub async fn begin_attempt(
        &self,
        username: &str,
        ip: Option<&str>,
    ) -> Result<Option<LoginLockout>> {
        if let Some(lockout) = self.check(username, ip).await? {
            return Ok(Some(lockout));
        }
        let window = self.config.window_secs.max(1);
        for (scope, id, max_attempts) in self.scopes(username, None) {
            let attempts = self
                .cache
                .increment(&Self::attempt_key(scope, &id), Some(window))
                .await?;
            if attempts > max_attempts {
                let lockout_secs = self.config.lockout_secs.max(1);
                let until = Timestamp::now().as_second() + lockout_secs as i64;
                self.cache
                    .set(
                        &Self::lock_key(scope, &id),
                        &until.to_string(),
                        Some(lockout_secs),
                    )
                    .await?;
                // ロック解除後は 0 回から数え直す
                self.cache.delete(&Self::attempt_key(scope, &id)).await?;
                self.cache.delete(&Self::fail_key(scope, &id)).await?;
                return Ok(Some(LoginLockout {
                    scope,
                    retry_after_secs: lockout_secs,
                }));
            }
        }
        Ok(None)
    }

    fn lock_key(scope: LockScope, id: &str) -> String {
        format!("login:lock:{}:{}", scope.as_str(), id)
    }

    /// ロック中なら残り時間の最も長いロックを返す
    pub async fn check(&self, username: &str, ip: Option<&str>) -> Result<Option<LoginLockout>> {
        let now = Timestamp::now().as_second();
        let mut lockout: Option<LoginLockout> = None;
        // 回数の上限は実行時に変わる（Admin Studio の上書き）ので、ここでは上限の値に関わらず、
        // 置かれているロックのキーをすべて見る（上限が 0 でも、ハニーポットなどが置いたロックは効く）
        for (scope, id, _) in self.scopes_with_max_ip(username, ip, 1) {
            let Some(value) = self.cache.get(&Self::lock_key(scope, &id)).await? else {
                continue;
            };
            // 解除時刻が読めない値でもキーが残っている間はロックとして扱う
            let retry_after_secs = value
                .parse::<i64>()
                .map(|until| (until - now).max(1) as u64)
                .unwrap_or(self.config.lockout_secs.max(1));
            if lockout
                .as_ref()
                .is_none_or(|l| retry_after_secs > l.retry_after_secs)
            {
                lockout = Some(LoginLockout {
                    scope,
                    retry_after_secs,
                });
            }
        }
        Ok(lockout)
    }

    /// 認証失敗を記録する。この失敗で上限に達した場合は、かけたロックを返す
    pub async fn record_failure(
        &self,
        username: &str,
        ip: Option<&str>,
    ) -> Result<Option<LoginLockout>> {
        self.record_failure_with_max_ip(username, ip, self.config.max_failures_per_ip)
            .await
    }

    /// IP 制限回数を動的に指定して認証失敗を記録する
    pub async fn record_failure_with_max_ip(
        &self,
        username: &str,
        ip: Option<&str>,
        max_failures_per_ip: u64,
    ) -> Result<Option<LoginLockout>> {
        let window = self.config.window_secs.max(1);
        let lockout_secs = self.config.lockout_secs.max(1);
        let mut lockout = None;
        for (scope, id, max_failures) in self.scopes_with_max_ip(username, ip, max_failures_per_ip)
        {
            let count = self
                .cache
                .increment(&Self::fail_key(scope, &id), Some(window))
                .await?;
            if count < max_failures {
                continue;
            }
            let until = Timestamp::now().as_second() + lockout_secs as i64;
            self.cache
                .set(
                    &Self::lock_key(scope, &id),
                    &until.to_string(),
                    Some(lockout_secs),
                )
                .await?;
            // ロック解除後は 0 回から数え直す
            self.cache.delete(&Self::fail_key(scope, &id)).await?;
            self.cache.delete(&Self::attempt_key(scope, &id)).await?;
            lockout.get_or_insert(LoginLockout {
                scope,
                retry_after_secs: lockout_secs,
            });
        }
        Ok(lockout)
    }

    /// ログイン成功時にユーザー名の失敗回数をリセットする。
    /// IP の失敗回数は、1 つの有効なアカウントで総当たりの計数を消せないようにリセットしない
    pub async fn record_success(&self, username: &str) -> Result<()> {
        for (scope, id, _) in self.scopes(username, None) {
            self.cache.delete(&Self::fail_key(scope, &id)).await?;
            self.cache.delete(&Self::attempt_key(scope, &id)).await?;
        }
        Ok(())
    }

    /// ユーザー名のロックと失敗回数を消す。消したロックがあれば `true`
    pub async fn unlock_username(&self, username: &str) -> Result<bool> {
        let mut had_lock = false;
        for (scope, id, _) in self.scopes_with_max_ip(username, None, 1) {
            had_lock |= self.cache.get(&Self::lock_key(scope, &id)).await?.is_some();
            self.cache.delete(&Self::lock_key(scope, &id)).await?;
            self.cache.delete(&Self::fail_key(scope, &id)).await?;
            self.cache.delete(&Self::attempt_key(scope, &id)).await?;
        }
        Ok(had_lock)
    }

    /// IP のロックと失敗回数を消す。消したロックがあれば `true`
    pub async fn unlock_ip(&self, ip: &str) -> Result<bool> {
        let lock = Self::lock_key(LockScope::Ip, ip);
        let had_lock = self.cache.get(&lock).await?.is_some();
        self.cache.delete(&lock).await?;
        self.cache
            .delete(&Self::fail_key(LockScope::Ip, ip))
            .await?;
        Ok(had_lock)
    }

    /// クライアント IP を即座にロックする（ハニーポットや悪意ある走査検知用）。
    /// ロック期間（秒）を返す。
    pub async fn lock_ip(&self, ip: &str, duration_secs: Option<u64>) -> Result<u64> {
        let lockout_secs = duration_secs.unwrap_or(self.config.lockout_secs.max(1));
        let until = Timestamp::now().as_second() + lockout_secs as i64;
        self.cache
            .set(
                &Self::lock_key(LockScope::Ip, ip),
                &until.to_string(),
                Some(lockout_secs),
            )
            .await?;
        self.cache
            .delete(&Self::fail_key(LockScope::Ip, ip))
            .await?;
        Ok(lockout_secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aegis_cache::MemoryCacheBackend;

    #[tokio::test]
    async fn test_check_sees_locks_even_when_the_configured_ip_max_is_zero() {
        // 設定ファイルは IP の上限なし（0）。Admin Studio の上書きやハニーポットが置いたロックは効く
        let limiter = limiter(config(5, 0));
        assert_eq!(limiter.check("bob", Some("192.0.2.9")).await.unwrap(), None);
        limiter
            .record_failure_with_max_ip("bob", Some("192.0.2.9"), 1)
            .await
            .unwrap();
        let lock = limiter.check("carol", Some("192.0.2.9")).await.unwrap();
        assert_eq!(lock.map(|l| l.scope), Some(LockScope::Ip));
        // 別の IP・別のユーザーは巻き込まない
        assert_eq!(
            limiter.check("carol", Some("192.0.2.10")).await.unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn test_unlock_clears_only_the_target() {
        let limiter = limiter(config(2, 100));
        for _ in 0..2 {
            limiter
                .record_failure("alice", Some("192.0.2.1"))
                .await
                .unwrap();
        }
        limiter
            .record_failure("bob", Some("192.0.2.1"))
            .await
            .unwrap();
        assert!(limiter.check("alice", None).await.unwrap().is_some());

        // 他のユーザーのロックは外れない
        assert!(!limiter.unlock_username("carol").await.unwrap());
        assert!(limiter.check("alice", None).await.unwrap().is_some());

        assert!(limiter.unlock_username("ALICE").await.unwrap());
        assert_eq!(limiter.check("alice", None).await.unwrap(), None);
        // 失敗回数も 0 に戻る（あと 1 回失敗してもロックされない）
        assert_eq!(limiter.record_failure("alice", None).await.unwrap(), None);

        limiter.lock_ip("192.0.2.5", Some(60)).await.unwrap();
        limiter.lock_ip("192.0.2.6", Some(60)).await.unwrap();
        assert!(limiter.unlock_ip("192.0.2.5").await.unwrap());
        assert_eq!(limiter.check("x", Some("192.0.2.5")).await.unwrap(), None);
        assert!(limiter
            .check("x", Some("192.0.2.6"))
            .await
            .unwrap()
            .is_some());
        assert!(!limiter.unlock_ip("192.0.2.5").await.unwrap());
    }

    fn limiter(config: LoginRateLimitConfig) -> LoginRateLimiter {
        LoginRateLimiter::new(Arc::new(MemoryCacheBackend::new()), config)
    }

    fn config(per_user: u64, per_ip: u64) -> LoginRateLimitConfig {
        LoginRateLimitConfig {
            enabled: true,
            max_failures_per_user: per_user,
            max_failures_per_ip: per_ip,
            window_secs: 60,
            lockout_secs: 120,
        }
    }

    #[tokio::test]
    async fn test_locks_username_after_max_failures() {
        let limiter = limiter(config(3, 0));
        let ip = Some("203.0.113.7");

        assert_eq!(limiter.record_failure("alice", ip).await.unwrap(), None);
        assert_eq!(limiter.record_failure("alice", ip).await.unwrap(), None);
        assert_eq!(limiter.check("alice", ip).await.unwrap(), None);

        let locked = limiter.record_failure("ALICE", ip).await.unwrap().unwrap();
        assert_eq!(locked.scope, LockScope::Username);
        assert_eq!(locked.retry_after_secs, 120);

        let lockout = limiter.check("Alice", None).await.unwrap().unwrap();

        assert!(lockout.retry_after_secs > 0 && lockout.retry_after_secs <= 300);
        assert_eq!(lockout.scope, LockScope::Username);
        assert!(lockout.retry_after_secs > 0 && lockout.retry_after_secs <= 120);
        // 他のユーザーには影響しない（IP 単位の制限は無効）
        assert_eq!(limiter.check("bob", ip).await.unwrap(), None);
    }

    #[tokio::test]
    async fn test_locks_ip_across_usernames_and_success_keeps_ip_count() {
        let limiter = limiter(config(0, 3));
        let ip = Some("203.0.113.7");

        limiter.record_failure("alice", ip).await.unwrap();
        limiter.record_failure("bob", ip).await.unwrap();
        limiter.record_success("carol").await.unwrap();
        let locked = limiter.record_failure("dave", ip).await.unwrap().unwrap();
        assert_eq!(locked.scope, LockScope::Ip);

        assert!(limiter.check("erin", ip).await.unwrap().is_some());
        assert_eq!(
            limiter.check("erin", Some("198.51.100.1")).await.unwrap(),
            None
        );
    }

    #[tokio::test]
    async fn test_success_resets_username_failures() {
        let limiter = limiter(config(2, 0));

        limiter.record_failure("alice", None).await.unwrap();
        limiter.record_success("alice").await.unwrap();
        assert_eq!(limiter.record_failure("alice", None).await.unwrap(), None);
        assert!(limiter
            .record_failure("alice", None)
            .await
            .unwrap()
            .is_some());
    }

    #[tokio::test]
    async fn test_disabled_never_locks() {
        let limiter = limiter(LoginRateLimitConfig {
            enabled: false,
            ..config(1, 1)
        });
        for _ in 0..5 {
            assert_eq!(
                limiter
                    .record_failure("alice", Some("203.0.113.7"))
                    .await
                    .unwrap(),
                None
            );
        }
        assert_eq!(
            limiter.check("alice", Some("203.0.113.7")).await.unwrap(),
            None
        );
    }
    #[tokio::test]
    async fn test_lock_ip_immediately() {
        let limiter = limiter(config(5, 5));
        let ip = "198.51.100.42";

        assert_eq!(limiter.check("bob", Some(ip)).await.unwrap(), None);
        let locked_secs = limiter.lock_ip(ip, Some(300)).await.unwrap();
        assert_eq!(locked_secs, 300);

        let lockout = limiter.check("bob", Some(ip)).await.unwrap().unwrap();
        assert_eq!(lockout.scope, LockScope::Ip);
        assert!(lockout.retry_after_secs > 0 && lockout.retry_after_secs <= 300);
    }

    /// 同時に何本送っても、検証まで進めるのはユーザーごとの上限の回数だけ（残りはロックで断る）
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn test_a_burst_of_attempts_is_cut_at_the_user_limit() {
        let limiter = Arc::new(limiter(config(5, 0)));
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..32 {
            let limiter = limiter.clone();
            tasks.spawn(async move { limiter.begin_attempt("alice", None).await.unwrap() });
        }
        let mut allowed = 0;
        while let Some(result) = tasks.join_next().await {
            if result.unwrap().is_none() {
                allowed += 1;
            }
        }
        assert_eq!(allowed, 5);
        assert!(limiter.check("alice", None).await.unwrap().is_some());
        // 別のユーザーは巻き込まない
        assert!(limiter.begin_attempt("bob", None).await.unwrap().is_none());
    }

    /// 成功したログインは試行の回数に残らない（正しくログインし続ける人を締め出さない）
    #[tokio::test]
    async fn test_successful_attempts_do_not_add_up() {
        let limiter = limiter(config(3, 0));
        for _ in 0..10 {
            assert!(limiter
                .begin_attempt("alice", None)
                .await
                .unwrap()
                .is_none());
            limiter.record_success("alice").await.unwrap();
        }
        // 失敗が続けば、上限でロックされる
        for _ in 0..3 {
            assert!(limiter
                .begin_attempt("alice", None)
                .await
                .unwrap()
                .is_none());
            limiter.record_failure("alice", None).await.unwrap();
        }
        assert!(limiter
            .begin_attempt("alice", None)
            .await
            .unwrap()
            .is_some());
    }
}
