# Zelria Android アプリ（WebView + Google AdMob 動画リワード）

`https://zelria.net/panel` をアプリ化し、**Google AdMob 動画リワード広告（+20 💎 / アプリ限定2倍）** と **下部バナー広告** をネイティブ統合した Android アプリプロジェクトです。

## ビルド・実行手順
1. **Android Studio** で `c:\PROJECT\MINEGAMES\android-app` フォルダを開く
2. Gradle Sync が完了したら、テスト端末またはエミュレータで **Run**（最初は Google 公式テスト広告が流れます）
3. 本番リリース前に、AdMob 管理画面で作成した **3つの ID** を差し替える：
   - **アプリ ID**：`app/src/main/AndroidManifest.xml` の `APPLICATION_ID`
   - **バナー広告ユニット ID**：`app/src/main/res/layout/activity_main.xml` の `ads:adUnitId`
   - **動画リワード広告ユニット ID**：`app/src/main/java/net/zelria/app/MainActivity.kt` の `REWARDED_AD_UNIT_ID`
4. `Build` → `Generate Signed Bundle / APK` から `.aab`（Google Play 用）または `.apk` を書き出す
