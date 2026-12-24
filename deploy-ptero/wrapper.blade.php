<!DOCTYPE html>
{{-- The theme's scheme class, id and setting attributes (ThemeDocument::htmlAttributes); values are escaped here. --}}
<html lang="{{ str_replace('_', '-', app()->getLocale()) }}" @foreach ($theme->htmlAttributes() as $attribute => $value){{ $attribute }}="{{ $value }}" @endforeach>
    <head>
        <title>{{ config('app.name', 'Pterodactyl') }}</title>

        @section('meta')
            <meta charset="utf-8">
            <meta http-equiv="X-UA-Compatible" content="IE=edge">
            <meta content="width=device-width, initial-scale=1" name="viewport">
            <meta name="csrf-token" content="{{ csrf_token() }}">
            <meta name="robots" content="noindex">
            {{-- An extension that registers one of these elements (registerHeadTags)
                 replaces the panel's default instead of adding a second one. An uploaded
                 logo is the default icon. --}}
            @unless ($extensionHead->replaces('link', 'apple-touch-icon'))
                <link rel="apple-touch-icon" sizes="180x180" href="{{ $siteConfiguration['logo'] ?? '/favicons/apple-touch-icon.png' }}">
            @endunless
            @unless ($extensionHead->replaces('link', 'icon'))
                @isset($siteConfiguration['logo'])
                    <link rel="icon" href="{{ $siteConfiguration['logo'] }}">
                @else
                    <link rel="icon" type="image/svg+xml" href="/favicons/favicon.svg">
                    <link rel="icon" type="image/png" href="/favicons/favicon-32x32.png" sizes="32x32">
                    <link rel="icon" type="image/png" href="/favicons/favicon-16x16.png" sizes="16x16">
                @endisset
            @endunless
            @unless ($extensionHead->replaces('link', 'manifest'))
                <link rel="manifest" href="/favicons/manifest.json">
            @endunless
            @unless ($extensionHead->replaces('link', 'mask-icon'))
                <link rel="mask-icon" href="/favicons/safari-pinned-tab.svg" color="#3d7bfd">
            @endunless
            @unless ($extensionHead->replaces('link', 'shortcut icon'))
                <link rel="shortcut icon" href="{{ $siteConfiguration['logo'] ?? '/favicons/favicon.ico' }}">
            @endunless
            @unless ($extensionHead->replaces('meta', 'msapplication-config'))
                <meta name="msapplication-config" content="/favicons/browserconfig.xml">
            @endunless
            {{-- data-theme-token: the SPA keeps this tag equal to the --theme-color token.
                 A theme-color registered by an extension is left exactly as rendered. --}}
            @unless ($extensionHead->replaces('meta', 'theme-color'))
                <meta name="theme-color" content="#0e4688" data-theme-token>
            @endunless
            {{ $extensionHead }}
        @show

        {{-- @json escapes < > & ' " so a stored value such as "<!--<script" cannot
             change how the browser parses these inline scripts. --}}
        @section('user-data')
            @if(!is_null(Auth::user()))
                <script>
                    window.PterodactylUser = @json(Auth::user()->toVueObject());
                </script>
            @endif
            @if(!empty($siteConfiguration))
                <script>
                    window.SiteConfiguration = @json($siteConfiguration);
                </script>
            @endif
        @show

        {{-- The "system" scheme preference is resolved before any stylesheet applies. --}}
        @if ($theme->systemScheme)
            <script>
                (function (root) {
                    var scheme = window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
                    root.className = scheme;
                    if (window.SiteConfiguration && window.SiteConfiguration.theme) {
                        window.SiteConfiguration.theme.scheme = scheme;
                    }
                })(document.documentElement);
            </script>
        @endif

        {{-- Setting tokens, escaped by their settings (ThemeSetting::tokenValue), so they print as is. --}}
        <style id="theme-settings">{!! $theme->style() !!}#zelria-sidebar #logo { flex: 0 0 auto !important; margin-bottom: 12px !important; }
#app > div:first-child { padding-left: 244px !important; padding-right: 24px !important; }
#app [class*=bg-neutral], #app [class*=bg-gray], #app [class*=bg-slate], #app input, #app textarea, #app select { background-color: #ffffff !important; color: #0f172a !important; border-color: #e2e8f0 !important; }
</style>

        @yield('assets')
        {!! $asset->css($asset::STYLESHEET_ENTRY) !!}
        @if ($theme->stylesheet !== null)
            <link rel="stylesheet" href="{{ $theme->stylesheet }}">
        @endif
        {!! $asset->cssImports('resources/scripts/index.tsx') !!}

        {{-- The import map must precede any module script: it lets runtime-loaded
             extension and theme bundles share the panel's React/TanStack/SDK module instances. --}}
        {!! $asset->importMap() !!}
        @foreach ($theme->modulePreloads() as $entry)
            <link rel="modulepreload" href="{{ $entry }}">
        @endforeach
    <style id="zelria-vertical-nav">
@media (min-width: 768px) {
  div[class*="NavigationBar"] {
    position: fixed !important;
    top: 0 !important;
    left: 0 !important;
    bottom: 0 !important;
    width: 220px !important;
    height: 100vh !important;
    flex-direction: column !important;
    z-index: 40 !important;
    border-right: 1px solid rgba(255,255,255,0.08);
  }
  div[class*="NavigationBar"] > div {
    flex-direction: column !important;
    align-items: stretch !important;
    height: 100% !important;
    max-width: 100% !important;
    padding: 14px 10px !important;
  }
  div[class*="RightNavigation"] {
    flex-direction: column !important;
    align-items: stretch !important;
    width: 100% !important;
    margin-top: 16px !important;
    gap: 6px !important;
  }
  div[class*="RightNavigation"] > a,
  div[class*="RightNavigation"] > button,
  div[class*="RightNavigation"] > div {
    width: 100% !important;
    height: auto !important;
    padding: 10px 14px !important;
    justify-content: flex-start !important;
    border-radius: 6px !important;
    border-bottom: 0 !important;
  }
  #app > div:first-child {
    padding-left: 220px !important;
  }
}
#zelria-sidebar #logo { flex: 0 0 auto !important; margin-bottom: 12px !important; }
#app > div:first-child { padding-left: 244px !important; padding-right: 24px !important; }
#app [class*=bg-neutral], #app [class*=bg-gray], #app [class*=bg-slate], #app input, #app textarea, #app select { background-color: #ffffff !important; color: #0f172a !important; border-color: #e2e8f0 !important; }
</style>
<style id="zelria-light-theme">
body, #app, #app > div {
  background-color: #f8fafc !important;
  color: #0f172a !important;
}
#zelria-sidebar {
  background-color: #ffffff !important;
  border-right: 1px solid #e2e8f0 !important;
  color: #0f172a !important;
}
#zelria-sidebar a, #zelria-sidebar button {
  color: #334155 !important;
  border: 0 !important;
  font-weight: 600 !important;
  font-size: 14px !important;
}
#zelria-sidebar a:hover, #zelria-sidebar button:hover {
  background-color: #f1f5f9 !important;
  color: #0f172a !important;
}
#zelria-sidebar #logo a {
  color: #0f172a !important;
  font-weight: 900 !important;
  font-size: 20px !important;
}
.bg-neutral-700, .bg-gray-700, div[class*="ContentBox"], div[class*="GreyRowBox"], div[class*="TitledGreyBox"] {
  background-color: #ffffff !important;
  border: 1px solid #e2e8f0 !important;
  color: #0f172a !important;
  box-shadow: 0 1px 2px rgba(0,0,0,0.04) !important;
}
h1, h2, h3, p, span, label {
  color: #0f172a;
}
#zelria-sidebar #logo { flex: 0 0 auto !important; margin-bottom: 12px !important; }
#app > div:first-child { padding-left: 244px !important; padding-right: 24px !important; }
#app [class*=bg-neutral], #app [class*=bg-gray], #app [class*=bg-slate], #app input, #app textarea, #app select { background-color: #ffffff !important; color: #0f172a !important; border-color: #e2e8f0 !important; }
</style>
<style>#app .shadow-md, #app .shadow-lg, #app .rounded { background-color: #ffffff !important; border: 1px solid #e2e8f0 !important; color: #0f172a !important; }</style>
<style>div[class*=SubNavigation] { background-color: #ffffff !important; border-bottom: 1px solid #e2e8f0 !important; } div[class*=SubNavigation] a { color: #475569 !important; } div[class*=SubNavigation] a.active { color: #0284c7 !important; } #app button[type=submit], #app button[class*=Button] { color: #ffffff !important; }</style>
<style>#app div:has(> div > a[href=/account]), #app div:has(> a[href=/account]) { background-color: #ffffff !important; border-bottom: 1px solid #e2e8f0 !important; } #app button[type=submit], #app button span { color: #ffffff !important; }</style>
<style>#app .rounded-md, #app .rounded-lg, #app .rounded-xl { background-color: #ffffff !important; border: 1px solid #e2e8f0 !important; color: #0f172a !important; } #app .rounded-md p, #app .rounded-lg p { color: #334155 !important; }</style>
<style>:root, html, body, #app { --background: #f8fafc !important; --card: #ffffff !important; --popover: #ffffff !important; --muted: #f1f5f9 !important; --border: #e2e8f0 !important; --foreground: #0f172a !important; --card-foreground: #0f172a !important; --muted-foreground: #64748b !important; } .bg-card { background-color: #ffffff !important; border-color: #e2e8f0 !important; color: #0f172a !important; }</style>
<style>#zelria-sidebar > div { justify-content: flex-start !important; gap: 12px !important; } #zelria-sidebar #logo { flex: 0 0 auto !important; height: auto !important; margin-bottom: 8px !important; } #zelria-sidebar button span { color: #334155 !important; }</style>
<style>#zelria-sidebar a.active, #zelria-sidebar a[aria-current=page] { background-color: #eff6ff !important; color: #2563eb !important; font-weight: 700 !important; border-left: 0 !important; box-shadow: none !important; } #zelria-sidebar a.active svg, #zelria-sidebar a[aria-current=page] svg { color: #2563eb !important; }</style>
<style>#zelria-sidebar a, #zelria-sidebar a:hover, #zelria-sidebar a.active { box-shadow: none !important; border-bottom: 0 !important; } #zelria-sidebar button, #zelria-sidebar button * { color: #334155 !important; opacity: 1 !important; }</style>
<style>#zelria-sidebar #logo a, #zelria-sidebar a[href=/] { background-color: transparent !important; }</style>
<style>#app button[type=button]:not([class*=bg-blue]):not([class*=bg-primary]) svg { color: #475569 !important; }</style>
<style>#app th, #app thead th { color: #475569 !important; }</style>
</head>
    <body class="{{ $css['body'] ?? 'bg-background' }}">
        @section('content')
            @yield('above-container')
            @yield('container')
            @yield('below-container')
        @show
        @section('scripts')
            {!! $asset->js('resources/scripts/index.tsx') !!}
        @show
    <script>
(function(){
  const dict = {
    "Pterodactyl® © 2015 - 2026": "© ZELRIA · Powered by Pterodactyl", "Manage your profile, credentials, and account security.": "プロフィール、認証情報、アカウントのセキュリティを管理します。",
"Update Password": "パスワード変更",
"CURRENT PASSWORD": "現在のパスワード", "Current Password": "現在のパスワード",
"NEW PASSWORD": "新しいパスワード", "New Password": "新しいパスワード",
"CONFIRM NEW PASSWORD": "新しいパスワード（確認）", "Confirm New Password": "新しいパスワード（確認）",
"UPDATE PASSWORD": "パスワードを更新",
"Update Email Address": "メールアドレス変更",
"EMAIL": "メールアドレス", "Email": "メールアドレス",
"CONFIRM PASSWORD": "パスワード確認", "Confirm Password": "パスワード確認",
"UPDATE EMAIL": "メールアドレスを更新", "Update Email": "メールアドレスを更新",
"Two-Step Verification": "二段階認証",
"ENABLE TWO-STEP": "二段階認証を有効にする", "Enable Two-Step": "二段階認証を有効にする",
"You do not currently have two-step verification enabled on your account. Click the button below to begin configuring it.": "現在、二段階認証は無効になっています。下のボタンから設定を開始できます。",
"Your new password should be at least 8 characters in length and unique to this website.": "新しいパスワードは8文字以上で、他のサイトと重複しないものを設定してください。",
"Create API Key": "API キーを作成",
"DESCRIPTION": "説明", "Description": "説明",
"A description of this API key.": "この API キーの説明を入力します。",
"ALLOWED IPS": "許可された IP", "Allowed IPs": "許可された IP",
"Leave blank to allow any IP address to use this API key, otherwise provide each IP address on a new line.": "空欄にするとすべての IP アドレスから利用できます。制限する場合は IP アドレスを1行ずつ入力してください。",
"CREATE": "作成", "Create": "作成",
"API Keys": "API キー一覧",
"No API keys": "API キーがありません",
"Create a key to use the client API from your own scripts and tools.": "独自のスクリプトやツールからクライアント API を利用するにはキーを作成してください。",
"Add SSH Key": "SSH キーを追加",
"SSH KEY NAME": "SSH キー名", "SSH Key Name": "SSH キー名",
"PUBLIC KEY": "公開鍵", "Public Key": "公開鍵",
"Enter your public SSH key.": "公開 SSH キーを入力してください。",
"SAVE": "保存", "Save": "保存",
"No SSH keys": "SSH キーがありません",
"Add a public key to sign in to SFTP without a password.": "公開鍵を追加すると、パスワードなしで SFTP にサインインできます。",
"All events": "すべてのイベント",
"Logged in": "ログインしました",
"Created a new user": "新しいユーザーを作成しました:",
"Search servers": "サーバーを検索",
"SEARCH TERM": "検索キーワード", "Search Term": "検索キーワード",
"Enter a server name, uuid, or allocation to begin searching.": "サーバー名、UUID、または割り当てポートを入力して検索します。",
"Showing your servers": "自分のサーバーのみ表示",
"Showing others' servers": "すべてのサーバーを表示", "SHOWING OTHERS' SERVERS": "すべてのサーバーを表示",
"Enable Two-Step Verification": "二段階認証を有効化",
"Help protect your account from unauthorized access. You'll be prompted for a verification code each time you sign in.": "不正アクセスからアカウントを保護します。サインインのたびに確認コードの入力が求められます。",
"Scan the QR code above using the two-step authentication app of your choice. Then, enter the 6-digit code generated into the field below.": "お好みの二段階認証アプリで上の QR コードをスキャンし、生成された6桁のコードを下に入力してください。",
"Account Password": "アカウントのパスワード",
"CANCEL": "キャンセル", "Cancel": "キャンセル",
"ENABLE": "有効化", "Enable": "有効化",
"Login to Continue": "ログインして続行",
    "Username or Email": "ユーザー名またはメールアドレス",
    "USERNAME OR EMAIL": "ユーザー名またはメールアドレス",
    "Password": "パスワード",
    "PASSWORD": "パスワード",
    "Login": "ログイン",
    "LOGIN": "ログイン",
    "Forgot password?": "パスワードをお忘れですか？",
    "FORGOT PASSWORD?": "パスワードをお忘れですか？",
    "Request Password Reset": "パスワードリセットをリクエスト",
    "Return to Login": "ログイン画面に戻る",
    "Dashboard": "ダッシュボード",
    "Servers": "サーバー一覧",
    "Account": "アカウント",
    "API Credentials": "API キー",
    "SSH Keys": "SSH キー",
    "Activity": "アクティビティ",
    "Admin": "管理画面",
    "Sign Out": "ログアウト",
    "Showing your servers.": "利用可能なサーバー一覧です。", "SHOWING YOUR SERVERS": "自分のサーバーのみ表示", "No servers yet": "サーバーがまだありません", "Servers you own or are invited to will appear here.": "所有または招待されたサーバーがここに表示されます。", "New server": "新規サーバー作成",
    "There are no other servers to display.": "表示できるサーバーがありません。",
    "There are no servers associated with your account.": "アカウントに紐づくサーバーがありません。",
    "Console": "コンソール",
    "Files": "ファイル",
    "Databases": "データベース",
    "Schedules": "スケジュール",
    "Users": "ユーザー",
    "Backups": "バックアップ",
    "Network": "ネットワーク",
    "Startup": "起動設定",
    "Settings": "設定",
    "Start": "起動",
    "Restart": "再起動",
    "Stop": "停止",
    "Kill": "強制終了",
    "Address": "接続先アドレス",
    "Uptime": "稼働時間",
    "CPU Load": "CPU 使用率",
    "Memory": "メモリ",
    "Disk": "ディスク",
    "Network (Inbound)": "ネットワーク (受信)",
    "Network (Outbound)": "ネットワーク (送信)",
    "File Manager": "ファイルマネージャー",
    "New Folder": "新規フォルダ",
    "Upload": "アップロード",
    "New File": "新規ファイル",
    "Save Content": "保存",
    "Return to File Manager": "ファイル一覧に戻る"
  };
  function translateNode(n) {
    if (n.nodeType === 3) {
      const t = n.nodeValue.trim();
      if (dict[t]) n.nodeValue = n.nodeValue.replace(t, dict[t]);
    } else if (n.nodeType === 1) {
      if (n.placeholder && dict[n.placeholder]) n.placeholder = dict[n.placeholder];
      for (let c = n.firstChild; c; c = c.nextSibling) translateNode(c);
    }
  }
  const obs = new MutationObserver((muts) => {
    for (const m of muts) {
      for (const n of m.addedNodes) translateNode(n);
    }
  });
  document.addEventListener("DOMContentLoaded", () => {
    translateNode(document.body);
    obs.observe(document.body, { childList: true, subtree: true });
  });
})();
</script>

<script id="zelria-vnav-js">
(function(){
  const labels = ['検索', 'サーバー', '管理画面', 'アカウント', 'ログアウト'];
  function applyVNav() {
    if (window.innerWidth < 768) return;
    const logo = document.getElementById('logo') || document.querySelector('a[href="/"]');
    if (!logo) return;
    const inner = logo.parentElement;
    const bar = inner && inner.parentElement;
    if (!bar || bar.dataset.vnav) return;
    bar.dataset.vnav = '1';
    bar.id = 'zelria-sidebar';
    logo.style.flex = '0 0 auto';
    logo.style.marginBottom = '12px';
    Object.assign(bar.style, {
      position: 'fixed', top: '0', left: '0', bottom: '0',
      width: '220px', height: '100vh', zIndex: '40',
      flexDirection: 'column', display: 'flex'
    });
    Object.assign(inner.style, {
      flexDirection: 'column', alignItems: 'stretch', justifyContent: 'flex-start',
      flex: '1 1 auto', minHeight: '0', overflowY: 'visible', maxWidth: '100%', padding: '18px 12px', display: 'flex'
    });
    const nav = inner.children[1];
    if (nav) {
      Object.assign(nav.style, {
        display: 'flex', flexDirection: 'column', alignItems: 'stretch',
        width: '100%', marginTop: '8px', gap: '4px', marginLeft: '0', flex: '0 0 auto'
      });
      Array.from(nav.children).forEach((el, idx) => {
        Object.assign(el.style, {
          display: 'flex', alignItems: 'center', gap: '10px',
          width: '100%', height: 'auto', padding: '9px 12px',
          justifyContent: 'flex-start', borderRadius: '8px'
        });
        if (!el.querySelector('.zelria-nav-lbl') && labels[idx]) {
          const sp = document.createElement('span');
          sp.className = 'zelria-nav-lbl';
          sp.textContent = labels[idx];
          el.appendChild(sp);
        }
      });
    }
    
  if (nav && !document.getElementById('zelria-nav-notif')) {
    var ni = document.createElement('a');
    ni.id = 'zelria-nav-notif';
    ni.href = '/account/activity';
    ni.style.cssText = 'display:flex;align-items:center;gap:10px;width:100%;padding:9px 12px;border-radius:8px;color:#334155;font-weight:600;font-size:14px;text-decoration:none;cursor:pointer';
    ni.innerHTML = '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9"/><path d="M10.3 21a1.94 1.94 0 0 0 3.4 0"/></svg><span>通知</span>';
    nav.insertBefore(ni, nav.lastElementChild);
  }

    const appChild = document.querySelector('#app > div');
    if (appChild) {
      appChild.style.paddingLeft = '244px';
      appChild.style.paddingRight = '24px';
    }
  }
  const obs = new MutationObserver(applyVNav);
  document.addEventListener('DOMContentLoaded', () => {
    applyVNav();
    obs.observe(document.body, { childList: true, subtree: true });
  });
})();
</script>

<style id="zelria-layout-fix">
@media (min-width: 768px) {
  body { padding-left: 220px !important; }
  #app > div:first-child { padding-left: 0 !important; padding-right: 0 !important; }
}
#app [class*=bg-neutral], #app [class*=bg-gray], #app [class*=bg-slate], #app input, #app textarea, #app select { background-color: #ffffff !important; color: #0f172a !important; border-color: #e2e8f0 !important; }
</style>
<script id="zelria-fix-dark">
(function(){
  function lighten() {
    document.querySelectorAll('#app div, #app section, #app form, #app input, #app textarea, #app select').forEach(el => {
      if (el.closest('#zelria-sidebar') || el.dataset.zelriaLight) return;
      const bg = getComputedStyle(el).backgroundColor;
      const m = bg.match(/^rgba?\((\d+),\s*(\d+),\s*(\d+)(?:,\s*([\d.]+))?\)/);
      if (m) {
        const r = +m[1], g = +m[2], b = +m[3], a = m[4] !== undefined ? +m[4] : 1;
        if (a > 0.1 && r < 140 && g < 150 && b < 165 && !(r === 0 && g === 0 && b === 0)) {
          el.dataset.zelriaLight = '1';
          const isInp = (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT');
          el.style.setProperty('background-color', isInp ? '#f8fafc' : '#ffffff', 'important');
          el.style.setProperty('border', '1px solid #e2e8f0', 'important');
          el.style.setProperty('color', '#0f172a', 'important');
        }
      }
    });
  }
  lighten();
  setInterval(lighten, 400);
})();
</script>
<script id="zelria-brand-js">
setInterval(function(){
  var logo = document.querySelector('#logo a, a[href="/"]');
  if (logo && logo.textContent.trim() === 'Pterodactyl') logo.textContent = 'Zelria';
  document.querySelectorAll('footer, div[data-ui="page-footer"], p').forEach(function(el){
    if (el.textContent.indexOf('2015 - 2026') !== -1 && !el.dataset.zelriaBrand) {
      el.dataset.zelriaBrand = '1';
      el.innerHTML = '© ZELRIA · Powered by <a href="https://pterodactyl.io" target="_blank" rel="noopener noreferrer" style="color:#64748b;text-decoration:underline">Pterodactyl</a>';
    }
  });
}, 500);
</script>

<script id="zelria-sidebar-bottom-js">
setInterval(function(){
  var sb = document.getElementById('zelria-sidebar');
  if (!sb) return;
  var inner = sb.querySelector('div');
  if (!inner || document.getElementById('zelria-sb-footer')) return;
  var foot = document.createElement('div');
  foot.id = 'zelria-sb-footer';
  foot.style.cssText = 'margin-top:auto;width:100%;box-sizing:border-box;padding:12px 16px;border-top:1px solid #e2e8f0;display:flex;align-items:center;justify-content:center';
  foot.innerHTML = '<div style="display:flex;align-items:center;gap:10px"><svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#64748b" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 7V4a1 1 0 0 0-1-1H5a2 2 0 0 0 0 4h15a1 1 0 0 1 1 1v4h-3a2 2 0 0 0 0 4h3a1 1 0 0 0 1-1v-2a1 1 0 0 0-1-1"/><path d="M3 5v14a2 2 0 0 0 2 2h15a1 1 0 0 0 1-1v-4"/></svg><div style="line-height:1.15"><div style="font-size:10px;color:#64748b;font-weight:700">残高</div><div style="font-size:14px;color:#16a34a;font-weight:900">0 円</div></div></div>';
  sb.appendChild(foot);
}, 500);
</script>
<style id="zelria-mobile-css">
@media (max-width: 767px) {
  #zelria-sidebar {
    position: fixed !important; top: 0; left: -240px; bottom: 0; width: 220px !important;
    z-index: 60 !important; transition: left .2s ease; background: #ffffff !important;
    border-right: 1px solid #e2e8f0 !important; display: flex !important; flex-direction: column !important;
  }
  #zelria-sidebar.open { left: 0 !important; box-shadow: 4px 0 20px rgba(0,0,0,.15); }
  #zelria-mob-btn { display: inline-flex !important; }
}
#zelria-mob-btn {
  display: none; position: fixed; top: 10px; left: 10px; z-index: 55;
  width: 36px; height: 36px; border-radius: 8px; border: 1px solid #e2e8f0;
  background: #ffffff; color: #0f172a; align-items: center; justify-content: center; cursor: pointer;
}
</style>
<button id="zelria-mob-btn" onclick="var s=document.getElementById('zelria-sidebar');if(s)s.classList.toggle('open')" title="メニュー">☰</button>
<script id="zelria-ux-js">
setInterval(function(){
  if (document.title.indexOf('Pterodactyl') !== -1) {
    document.title = document.title.replace(/Pterodactyl/g, 'Zelria');
  }
  document.querySelectorAll('code, span').forEach(function(el){
    if (el.dataset.zelriaCopy) return;
    var t = el.textContent.trim();
    if (/^[a-zA-Z0-9.-]+:\d{4,5}$/.test(t)) {
      el.dataset.zelriaCopy = '1';
      el.style.cursor = 'pointer';
      el.title = 'クリックしてコピー';
      el.addEventListener('click', function(e){
        e.stopPropagation();
        if (navigator.clipboard) navigator.clipboard.writeText(t);
        var orig = el.textContent;
        el.textContent = t + ' (コピーしました)';
        setTimeout(function(){ el.textContent = orig; }, 1200);
      });
    }
  });
}, 600);
</script>
<div id="zelria-modal-bg" style="display:none;position:fixed;inset:0;background:rgba(15,23,42,.45);z-index:200;align-items:center;justify-content:center" onclick="if(event.target===this)this.style.display='none'">
  <div style="background:#fff;color:#0f172a;border-radius:12px;max-width:440px;width:90%;padding:22px 24px;box-shadow:0 20px 40px rgba(0,0,0,.2)">
    <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:12px">
      <b id="zelria-modal-title" style="font-size:17px"></b>
      <button onclick="document.getElementById('zelria-modal-bg').style.display='none'" style="border:0;background:transparent;font-size:18px;cursor:pointer;color:#64748b">✕</button>
    </div>
    <div id="zelria-modal-body" style="font-size:14px;color:#334155;line-height:1.6"></div>
  </div>
</div>
<script id="zelria-modals-js">
function openZelriaModal(title, html) {
  document.getElementById('zelria-modal-title').textContent = title;
  document.getElementById('zelria-modal-body').innerHTML = html;
  document.getElementById('zelria-modal-bg').style.display = 'flex';
}
setInterval(function(){
  var foot = document.getElementById('zelria-sb-footer');
  if (foot && !foot.dataset.modalBind) {
    foot.dataset.modalBind = '1';
    foot.style.cursor = 'pointer';
    foot.onclick = function(){ openZelriaModal('残高・プラン', '<p>現在の残高: <b style="color:#16a34a">0 円</b></p><p style="margin-top:8px;color:#64748b">現在は無料プランでご利用いただけます。</p>'); };
  }
  var notif = document.getElementById('zelria-nav-notif');
  if (notif && !notif.dataset.modalBind) {
    notif.dataset.modalBind = '1';
    notif.onclick = function(e){
      e.preventDefault();
      openZelriaModal('お知らせ', '<div style="padding:10px;border:1px solid #e2e8f0;border-radius:8px"><b>Zelria Panel 稼働中</b><div style="font-size:12px;color:#64748b;margin-top:4px">node-01 (n1.addns.net) がオンラインです。</div></div>');
    };
  }
}, 600);
</script>
</body>
</html>
