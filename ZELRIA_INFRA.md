# Zelria インフラ・プロキシ・リリース情報メモ

## 1. サーバー・プロキシ構成
- **Web パネル / LP URL**: `https://zelria.net`
- **ゲーム接続先（プロキシ / エンドポイント）**: `n1.addns.net:<ランダムポート>`
- **バックエンドサーバー**: `192.168.0.180`（SSH: `root@192.168.0.180`）
- **サービス**: `zelria-panel.service`（ポート `8080`）
- **ソースコード**: `src/bin/panel.rs`
- **Scale-to-Zero / 自動起動**:
  - ジェム残高がある部屋への接続で自動起動（Sleeper がポートを監視）
  - `tenants.json`, `users.json`, `gems.json`, `drive_tokens.json`, `tickets.json` で状態管理

## 2. Google Play / Android アプリ (`net.zelria.app`)
- **パッケージ名**: `net.zelria.app`
- **ターゲット API**: `compileSdk = 36`, `targetSdk = 36`, `minSdk = 24`
- **現在のビルド**: `versionCode = 4`, `versionName = "2.0.2"`
- **App Bundle 出力先**: `android-app/app/build/outputs/bundle/release/app-release.aab`
- **署名キーストア**: `android-app/app/zelria-upload.jks`（alias: `zelria`, pass: `ZelriaPlay2026!`）
- **Google OAuth クライアント ID**: `313293291884-dt0e8h0iqmii48g1p2kp8vnh5ont5ckl.apps.googleusercontent.com`
- **Google Play 審査用アカウント**: `play-review@zelria.net`（ルーム数・広告制限なし）
- **アカウント削除リクエスト URL**: `https://zelria.net/delete-account`（`GET /delete-account`, `POST /api/delete-account`）
- **ストア用アセット**: `store-assets/`
  - `icon_512.png` (512×512)
  - `feature_1024x500.png` (1024×500)
  - `screenshot_1.png`, `screenshot_2.png` (720×1560)

## 3. 広告設定
- **AdSense**: `ca-pub-2770247932482616` / `pub-3766933686064157`
- **その他**: `bauval.org` / `n6wxm.com`（アプリ・管理画面は広告なし）

## 4. これまでの実装・対応まとめ
1. **Web パネル・LP・基盤 (`src/bin/panel.rs`, `panel/index.html`, `panel/lp.html`)**
   - Scale-to-Zero（自動スリープ＆接続時自動起動）対応 Minecraft サーバーホスティング
   - 部屋ごとのジェムタンク・ジェム応援リンク・任意数投入・確認画面
   - 部屋詳細表示（データセンター `SDJ` / ラック / 機番 / 部屋ID / 識別ID / 技術ID）＆コンソール表示・コマンド送信
   - チケット方式のサポート窓口・運営専用管理画面（広告なし・チケット一覧強化）
   - Google Drive バックアップ連携
2. **広告・Google 審査対策**
   - AdSense (`ca-pub-2770247932482616`)・`ads.txt`・`robots.txt`・プライバシーポリシー・利用規約・お問い合わせフォーム整備
   - 広告ブロッカー検知警告の実装
3. **Android ネイティブアプリ (`android-app/`, `net.zelria.app`)**
   - Jetpack Compose Material 3 によるネイティブ実装（Web とは分離）
   - 端末内 Google アカウント選択ログイン、ダッシュボード、コンソール、チケット機能
   - API レベル 36 対応、`SYMBOL_TABLE` デバッグシンボル同梱、`versionCode = 4` (`2.0.2`) ビルド完了
4. **Google Play ストア公開準備**
   - ストアアセット作成（アイコン・フィーチャー・実機スクリーンショット2枚）
   - 審査用アカウント `play-review@zelria.net`（制限解除済み）
   - データ削除リクエストページ `https://zelria.net/delete-account` 公開・疎通確認済み
