-- スタッフのメールアドレスは 1 人に 1 つ（MySQL の既定の照合順序は大文字・小文字を区別しない。未設定は何人でもよい）。
-- パスワードの再設定などでメールアドレスからアカウントを決めるため。重複していると、この手順は失敗して
-- 起動しない（ユーザーは消さない）。docs/authentication.md の「メールアドレスの重複」の手順で直してから起動し直す
CREATE UNIQUE INDEX idx_aegis_users_email ON _aegis_users (email);
