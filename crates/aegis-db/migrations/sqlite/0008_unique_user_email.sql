-- スタッフのメールアドレスは 1 人に 1 つ（大文字・小文字は区別しない。未設定は何人でもよい）。
-- パスワードの再設定などでメールアドレスからアカウントを決めるため。重複していると、この手順は失敗して
-- 起動しない（ユーザーは消さない）。docs/authentication.md の「メールアドレスの重複」の手順で直してから起動し直す
CREATE UNIQUE INDEX IF NOT EXISTS idx_aegis_users_email ON _aegis_users (LOWER(email));
