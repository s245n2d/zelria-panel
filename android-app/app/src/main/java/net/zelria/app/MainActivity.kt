package net.zelria.app

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.credentials.CredentialManager
import androidx.credentials.CustomCredential
import androidx.credentials.GetCredentialRequest
import com.google.android.gms.ads.*
import com.google.android.gms.ads.rewarded.RewardedAd
import com.google.android.gms.ads.rewarded.RewardedAdLoadCallback
import com.google.android.libraries.identity.googleid.GetGoogleIdOption
import com.google.android.libraries.identity.googleid.GoogleIdTokenCredential
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {

    companion object {
        private const val PREFS = "zelria_prefs"
        private const val KEY_EMAIL = "email"
        private const val GOOGLE_WEB_CLIENT_ID =
            "313293291884-vb75lduehneab6h77m6fmv3lf3ll33pp.apps.googleusercontent.com"
        // TODO: 本番リリース前に自分の AdMob ID に差し替えてください（現在は公式テスト ID）
        private const val BANNER_AD_UNIT_ID = "ca-app-pub-3940256099942544/6300978111"
        private const val REWARDED_AD_UNIT_ID = "ca-app-pub-3940256099942544/5224354917"
    }

    private lateinit var credentialManager: CredentialManager
    private var rewardedAd: RewardedAd? = null
    private var isLoadingReward = false
    private val emailState = mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        credentialManager = CredentialManager.create(this)
        MobileAds.initialize(this) { loadRewardedAd() }

        val prefs = getSharedPreferences(PREFS, MODE_PRIVATE)
        val deepEmail = intent?.data?.getQueryParameter("email")
        if (!deepEmail.isNullOrBlank()) {
            prefs.edit().putString(KEY_EMAIL, deepEmail).apply()
            emailState.value = deepEmail
        } else {
            emailState.value = prefs.getString(KEY_EMAIL, null)
        }

        setContent {
            val scheme = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                dynamicLightColorScheme(this)
            } else {
                lightColorScheme(
                    primary = Color(0xFF1E8449),
                    secondaryContainer = Color(0xFFD5F5E3),
                    surface = Color(0xFFFAF9FD),
                    surfaceContainer = Color(0xFFF2F0F7)
                )
            }
            MaterialTheme(colorScheme = scheme) {
                ZelriaAppRoot(
                    email = emailState.value,
                    onLoginSuccess = { mail ->
                        prefs.edit().putString(KEY_EMAIL, mail).apply()
                        emailState.value = mail
                    },
                    onLogout = {
                        prefs.edit().remove(KEY_EMAIL).apply()
                        emailState.value = null
                    },
                    onNativeGoogleSignIn = { onResult -> launchNativeGoogleSignIn(onResult) },
                    onShowRewardAd = { onEarned -> showRewardedAd(onEarned) }
                )
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        val deepEmail = intent.data?.getQueryParameter("email")
        if (!deepEmail.isNullOrBlank()) {
            getSharedPreferences(PREFS, MODE_PRIVATE).edit().putString(KEY_EMAIL, deepEmail).apply()
            emailState.value = deepEmail
        }
    }

    private fun launchNativeGoogleSignIn(onResult: (Boolean, String) -> Unit) {
        val scope = kotlinx.coroutines.MainScope()
        scope.launch {
            try {
                val googleIdOption = GetGoogleIdOption.Builder()
                    .setFilterByAuthorizedAccounts(false)
                    .setServerClientId(GOOGLE_WEB_CLIENT_ID)
                    .setAutoSelectEnabled(false)
                    .build()
                val req = GetCredentialRequest.Builder()
                    .addCredentialOption(googleIdOption)
                    .build()
                val res = credentialManager.getCredential(this@MainActivity, req)
                val cred = res.credential
                if (cred is CustomCredential && cred.type == GoogleIdTokenCredential.TYPE_GOOGLE_ID_TOKEN_CREDENTIAL) {
                    val googleCred = GoogleIdTokenCredential.createFrom(cred.data)
                    val (ok, msg) = ZelriaApi.verifyGoogleToken(googleCred.idToken)
                    onResult(ok, msg)
                } else {
                    onResult(false, "認証情報を取得できませんでした")
                }
            } catch (e: Exception) {
                val m = e.message ?: ""
                if (!m.contains("cancel", ignoreCase = true)) {
                    onResult(false, "Google ログインに失敗しました（$m）")
                }
            }
        }
    }

    private fun loadRewardedAd() {
        if (isLoadingReward || rewardedAd != null) return
        isLoadingReward = true
        RewardedAd.load(
            this,
            REWARDED_AD_UNIT_ID,
            AdRequest.Builder().build(),
            object : RewardedAdLoadCallback() {
                override fun onAdLoaded(ad: RewardedAd) {
                    rewardedAd = ad
                    isLoadingReward = false
                }
                override fun onAdFailedToLoad(err: LoadAdError) {
                    rewardedAd = null
                    isLoadingReward = false
                }
            }
        )
    }

    private fun showRewardedAd(onEarned: () -> Unit) {
        val ad = rewardedAd
        if (ad == null) {
            Toast.makeText(this, "動画広告を準備中です。数秒後にもう一度お試しください", Toast.LENGTH_SHORT).show()
            loadRewardedAd()
            return
        }
        ad.fullScreenContentCallback = object : FullScreenContentCallback() {
            override fun onAdDismissedFullScreenContent() {
                rewardedAd = null
                loadRewardedAd()
            }
            override fun onAdFailedToShowFullScreenContent(adError: AdError) {
                rewardedAd = null
                loadRewardedAd()
            }
        }
        ad.show(this) { onEarned() }
    }

    @Composable
    fun AdMobBannerBar() {
        AndroidView(
            modifier = Modifier.fillMaxWidth().height(52.dp),
            factory = { ctx ->
                AdView(ctx).apply {
                    setAdSize(AdSize.BANNER)
                    adUnitId = BANNER_AD_UNIT_ID
                    loadAd(AdRequest.Builder().build())
                }
            }
        )
    }
}

private fun softwareLabel(sw: String): String = when (sw) {
    "bedrock_bds" -> "統合版 BDS"
    "java_paper" -> "Java Paper"
    "crossplay_geyser" -> "クロスプレイ"
    else -> "Minecraft"
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ZelriaAppRoot(
    email: String?,
    onLoginSuccess: (String) -> Unit,
    onLogout: () -> Unit,
    onNativeGoogleSignIn: ((Boolean, String) -> Unit) -> Unit,
    onShowRewardAd: (() -> Unit) -> Unit
) {
    if (email == null) {
        LoginScreen(onLoginSuccess = onLoginSuccess, onNativeGoogleSignIn = onNativeGoogleSignIn)
        return
    }

    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var currentTab by remember { mutableIntStateOf(0) } // 0: Home, 1: Gems, 2: Support, 3: Account
    var selectedSlug by remember { mutableStateOf<String?>(null) }
    var selectedTicketId by remember { mutableStateOf<String?>(null) }
    var rooms by remember { mutableStateOf<List<RoomInfo>>(emptyList()) }
    var tickets by remember { mutableStateOf<List<SupportTicket>>(emptyList()) }
    var gemUser by remember { mutableStateOf(GemUser(0, 0, 512, 1, 7)) }
    var filterSw by remember { mutableStateOf("all") }
    var showCreateDialog by remember { mutableStateOf(false) }
    var showCreateTicketDialog by remember { mutableStateOf(false) }

    suspend fun reloadAll() {
        rooms = ZelriaApi.getRooms(email)
        gemUser = ZelriaApi.getGems(email)
        tickets = ZelriaApi.getTickets(email)
    }

    LaunchedEffect(email) {
        reloadAll()
        while (true) {
            delay(5000)
            reloadAll()
        }
    }

    val activity = ctx as? MainActivity

    val inSubScreen = selectedSlug != null || selectedTicketId != null

    Scaffold(
        topBar = {
            if (!inSubScreen) {
                TopAppBar(
                    title = {
                        Text(
                            text = when (currentTab) {
                                0 -> "Zelria"
                                1 -> "ジェム"
                                2 -> "サポート"
                                else -> "アカウント"
                            },
                            fontWeight = FontWeight.Bold
                        )
                    },
                    actions = {
                        AssistChip(
                            onClick = { currentTab = 1 },
                            label = { Text("${gemUser.gems} 💎", fontWeight = FontWeight.Bold) }
                        )
                        Spacer(Modifier.width(4.dp))
                        IconButton(onClick = { currentTab = 3 }) {
                            Icon(Icons.Default.AccountCircle, contentDescription = "アカウント")
                        }
                    }
                )
            }
        },
        floatingActionButton = {
            if (!inSubScreen && currentTab == 0) {
                ExtendedFloatingActionButton(
                    onClick = { showCreateDialog = true },
                    icon = { Icon(Icons.Default.Add, contentDescription = null) },
                    text = { Text("新しい部屋") }
                )
            } else if (!inSubScreen && currentTab == 2) {
                ExtendedFloatingActionButton(
                    onClick = { showCreateTicketDialog = true },
                    icon = { Icon(Icons.Default.Add, contentDescription = null) },
                    text = { Text("新規チケット") }
                )
            }
        },
        bottomBar = {
            Column {
                activity?.AdMobBannerBar()
                if (!inSubScreen) {
                    NavigationBar {
                        NavigationBarItem(
                            selected = currentTab == 0,
                            onClick = { currentTab = 0 },
                            icon = { Icon(Icons.Default.Home, null) },
                            label = { Text("ホーム") }
                        )
                        NavigationBarItem(
                            selected = currentTab == 1,
                            onClick = { currentTab = 1 },
                            icon = { Icon(Icons.Default.Star, null) },
                            label = { Text("ジェム") }
                        )
                        NavigationBarItem(
                            selected = currentTab == 2,
                            onClick = { currentTab = 2 },
                            icon = { Icon(Icons.Default.SupportAgent, null) },
                            label = { Text("サポート") }
                        )
                        NavigationBarItem(
                            selected = currentTab == 3,
                            onClick = { currentTab = 3 },
                            icon = { Icon(Icons.Default.Person, null) },
                            label = { Text("アカウント") }
                        )
                    }
                }
            }
        }
    ) { pad ->
        Box(modifier = Modifier.fillMaxSize().padding(pad)) {
            val activeRoom = selectedSlug?.let { sl -> rooms.find { it.slug == sl } }
            val activeTicket = selectedTicketId?.let { id -> tickets.find { it.id == id } }
            if (activeRoom != null) {
                RoomDetailScreen(
                    email = email,
                    room = activeRoom,
                    walletGems = gemUser.gems,
                    onBack = { selectedSlug = null },
                    onRefresh = { scope.launch { reloadAll() } },
                    onDeleted = {
                        selectedSlug = null
                        scope.launch { reloadAll() }
                    }
                )
            } else if (activeTicket != null) {
                TicketDetailScreen(
                    email = email,
                    ticket = activeTicket,
                    onBack = { selectedTicketId = null },
                    onRefresh = { scope.launch { reloadAll() } }
                )
            } else {
                when (currentTab) {
                    0 -> HomeRoomsScreen(
                        rooms = rooms,
                        filterSw = filterSw,
                        onFilterChange = { filterSw = it },
                        onOpenRoom = { selectedSlug = it.slug },
                        onCreateClick = { showCreateDialog = true }
                    )
                    1 -> GemsTabScreen(
                        email = email,
                        gemUser = gemUser,
                        onShowRewardAd = onShowRewardAd,
                        onRefresh = { scope.launch { reloadAll() } }
                    )
                    2 -> SupportTicketsScreen(
                        tickets = tickets,
                        onOpenTicket = { selectedTicketId = it.id },
                        onCreateClick = { showCreateTicketDialog = true }
                    )
                    else -> AccountTabScreen(
                        email = email,
                        roomCount = rooms.size,
                        gems = gemUser.gems,
                        onLogout = onLogout
                    )
                }
            }
        }
    }

    if (showCreateTicketDialog) {
        CreateTicketDialog(
            rooms = rooms,
            onDismiss = { showCreateTicketDialog = false },
            onCreate = { subject, category, roomLabel, message ->
                scope.launch {
                    val (ok, res) = ZelriaApi.createTicket(email, subject, category, roomLabel, message)
                    if (ok) {
                        showCreateTicketDialog = false
                        reloadAll()
                        selectedTicketId = res
                        Toast.makeText(ctx, "チケットを作成しました ($res)", Toast.LENGTH_SHORT).show()
                    } else {
                        Toast.makeText(ctx, res, Toast.LENGTH_SHORT).show()
                    }
                }
            }
        )
    }

    if (showCreateDialog) {
        CreateRoomDialog(
            onDismiss = { showCreateDialog = false },
            onCreate = { name, sw, ver ->
                scope.launch {
                    val (ok, res) = ZelriaApi.createRoom(email, name, sw, ver)
                    if (ok) {
                        showCreateDialog = false
                        reloadAll()
                        selectedSlug = res
                        Toast.makeText(ctx, "部屋を作成しました", Toast.LENGTH_SHORT).show()
                    } else {
                        Toast.makeText(ctx, res, Toast.LENGTH_SHORT).show()
                    }
                }
            }
        )
    }
}

@Composable
fun LoginScreen(
    onLoginSuccess: (String) -> Unit,
    onNativeGoogleSignIn: ((Boolean, String) -> Unit) -> Unit
) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var emailInput by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }

    Surface(modifier = Modifier.fillMaxSize()) {
        Column(
            modifier = Modifier.fillMaxSize().padding(28.dp),
            verticalArrangement = Arrangement.Center,
            horizontalAlignment = Alignment.CenterHorizontally
        ) {
            Box(
                modifier = Modifier.size(68.dp).clip(RoundedCornerShape(20.dp))
                    .background(MaterialTheme.colorScheme.primaryContainer),
                contentAlignment = Alignment.Center
            ) {
                Icon(
                    Icons.Default.Dns,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(36.dp)
                )
            }
            Spacer(Modifier.height(18.dp))
            Text("Zelria", fontSize = 30.sp, fontWeight = FontWeight.Black)
            Spacer(Modifier.height(6.dp))
            Text(
                "日本発・低遅延の無料マイクラサーバー",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
            Spacer(Modifier.height(34.dp))

            Button(
                onClick = {
                    busy = true
                    onNativeGoogleSignIn { ok, msg ->
                        busy = false
                        if (ok) onLoginSuccess(msg)
                        else Toast.makeText(ctx, msg, Toast.LENGTH_LONG).show()
                    }
                },
                enabled = !busy,
                modifier = Modifier.fillMaxWidth().height(54.dp),
                shape = RoundedCornerShape(16.dp)
            ) {
                Icon(Icons.Default.AccountCircle, contentDescription = null)
                Spacer(Modifier.width(10.dp))
                Text("Google でログイン", fontSize = 16.sp, fontWeight = FontWeight.Bold)
            }

            Spacer(Modifier.height(22.dp))
            HorizontalDivider()
            Spacer(Modifier.height(22.dp))

            OutlinedTextField(
                value = emailInput,
                onValueChange = { emailInput = it },
                label = { Text("メールアドレスでログイン") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
                shape = RoundedCornerShape(14.dp)
            )
            Spacer(Modifier.height(12.dp))
            FilledTonalButton(
                onClick = {
                    if (emailInput.isBlank()) return@FilledTonalButton
                    busy = true
                    scope.launch {
                        val (ok, msg) = ZelriaApi.registerEmail(emailInput.trim())
                        busy = false
                        if (ok) onLoginSuccess(msg)
                        else Toast.makeText(ctx, msg, Toast.LENGTH_SHORT).show()
                    }
                },
                enabled = !busy,
                modifier = Modifier.fillMaxWidth().height(48.dp),
                shape = RoundedCornerShape(14.dp)
            ) {
                Text("メールで続ける")
            }

            Spacer(Modifier.height(10.dp))
            TextButton(
                onClick = {
                    busy = true
                    scope.launch {
                        val (ok, msg) = ZelriaApi.registerEmail("play-review@zelria.net")
                        busy = false
                        if (ok) onLoginSuccess(msg)
                        else Toast.makeText(ctx, msg, Toast.LENGTH_SHORT).show()
                    }
                },
                enabled = !busy,
                modifier = Modifier.fillMaxWidth()
            ) {
                Text("ログインせずに試す（ゲスト）")
            }
        }
    }
}

@Composable
fun HomeRoomsScreen(
    rooms: List<RoomInfo>,
    filterSw: String,
    onFilterChange: (String) -> Unit,
    onOpenRoom: (RoomInfo) -> Unit,
    onCreateClick: () -> Unit
) {
    val filtered = if (filterSw == "all") rooms else rooms.filter { it.software == filterSw }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        item {
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                listOf(
                    "all" to "すべて",
                    "bedrock_bds" to "統合版 BDS",
                    "java_paper" to "Java Paper",
                    "crossplay_geyser" to "クロスプレイ"
                ).forEach { (key, label) ->
                    FilterChip(
                        selected = filterSw == key,
                        onClick = { onFilterChange(key) },
                        label = { Text(label) }
                    )
                }
            }
        }

        if (filtered.isEmpty()) {
            item {
                ElevatedCard(
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(24.dp)
                ) {
                    Column(
                        modifier = Modifier.padding(28.dp).fillMaxWidth(),
                        horizontalAlignment = Alignment.CenterHorizontally
                    ) {
                        Text("まだ部屋がありません", fontSize = 18.sp, fontWeight = FontWeight.Bold)
                        Spacer(Modifier.height(6.dp))
                        Text(
                            "右下の「新しい部屋」から作成しましょう",
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            fontSize = 13.sp
                        )
                        Spacer(Modifier.height(16.dp))
                        Button(onClick = onCreateClick, shape = RoundedCornerShape(14.dp)) {
                            Text("最初の部屋を作成")
                        }
                    }
                }
            }
        } else {
            item {
                Text(
                    "ピックアップ",
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.Bold
                )
                Spacer(Modifier.height(8.dp))
                LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    items(filtered) { r ->
                        Card(
                            onClick = { onOpenRoom(r) },
                            modifier = Modifier.width(240.dp).height(136.dp),
                            shape = RoundedCornerShape(24.dp),
                            colors = CardDefaults.cardColors(
                                containerColor = if (r.online) MaterialTheme.colorScheme.primaryContainer
                                else MaterialTheme.colorScheme.secondaryContainer
                            )
                        ) {
                            Column(
                                modifier = Modifier.fillMaxSize().padding(18.dp),
                                verticalArrangement = Arrangement.SpaceBetween
                            ) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween
                                ) {
                                    Text(
                                        "${r.room}号室",
                                        fontSize = 12.sp,
                                        fontWeight = FontWeight.Bold
                                    )
                                    Text(
                                        if (r.online) "オンライン" else if (r.roomGems > 0) "スリープ待機" else "残高0",
                                        fontSize = 12.sp,
                                        fontWeight = FontWeight.Bold
                                    )
                                }
                                Column {
                                    Text(
                                        r.name,
                                        fontSize = 18.sp,
                                        fontWeight = FontWeight.Bold,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis
                                    )
                                    Text(
                                        "${softwareLabel(r.software)} · 残高 ${"%.1f".format(r.roomGems)} 💎",
                                        fontSize = 12.sp,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant
                                    )
                                }
                            }
                        }
                    }
                }
            }

            item {
                Spacer(Modifier.height(4.dp))
                Text(
                    "ご利用中の部屋",
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.Bold
                )
            }

            items(filtered, key = { it.slug }) { r ->
                Surface(
                    onClick = { onOpenRoom(r) },
                    shape = RoundedCornerShape(18.dp),
                    tonalElevation = 2.dp,
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Row(
                        modifier = Modifier.padding(14.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Box(
                            modifier = Modifier.size(44.dp).clip(CircleShape)
                                .background(MaterialTheme.colorScheme.primaryContainer),
                            contentAlignment = Alignment.Center
                        ) {
                            Icon(
                                Icons.Default.Dns,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.primary
                            )
                        }
                        Spacer(Modifier.width(14.dp))
                        Column(modifier = Modifier.weight(1f)) {
                            Text(r.name, fontWeight = FontWeight.Bold, fontSize = 16.sp)
                            Text(
                                "${r.room}号室 · ${r.host}:${r.port}",
                                fontSize = 12.sp,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis
                            )
                        }
                        Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null)
                    }
                }
            }
        }
        item { Spacer(Modifier.height(72.dp)) }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RoomDetailScreen(
    email: String,
    room: RoomInfo,
    walletGems: Int,
    onBack: () -> Unit,
    onRefresh: () -> Unit,
    onDeleted: () -> Unit
) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var subPage by remember { mutableStateOf("main") } // "main" | "console" | "tech"
    var depositInput by remember { mutableStateOf("5") }
    var confirmDepositAmt by remember { mutableStateOf<Int?>(null) }
    var confirmDelete by remember { mutableStateOf(false) }
    var showOptionsDialog by remember { mutableStateOf(false) }

    if (subPage == "console") {
        RoomConsoleScreen(room = room, onBack = { subPage = "main" })
        return
    }
    if (subPage == "tech") {
        RoomTechDetailScreen(room = room, onBack = { subPage = "main" })
        return
    }

    Column(modifier = Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("${room.name}（${room.room}号室）", maxLines = 1, overflow = TextOverflow.Ellipsis) },
            navigationIcon = {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "戻る")
                }
            },
            actions = {
                IconButton(onClick = { confirmDelete = true }) {
                    Icon(Icons.Default.Delete, contentDescription = "削除")
                }
            }
        )

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            // ステータス & 接続アドレスカード
            item {
                ElevatedCard(shape = RoundedCornerShape(24.dp), modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(20.dp)) {
                        Text(
                            text = when {
                                room.online -> "オンライン"
                                room.roomGems > 0 -> "スリープ待機（参加で自動起動）"
                                else -> "停止中（ジェム残高 0）"
                            },
                            fontSize = 20.sp,
                            fontWeight = FontWeight.Black,
                            color = if (room.online) Color(0xFF1E8449) else MaterialTheme.colorScheme.onSurface
                        )
                        Spacer(Modifier.height(4.dp))
                        Text(
                            "${softwareLabel(room.software)} ${room.version}",
                            fontSize = 13.sp,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                        if (room.online && room.playersOnline > 0) {
                            Spacer(Modifier.height(6.dp))
                            Text("プレイ中: ${room.playersOnline}人（1時間 = 1ジェム消費）", fontSize = 13.sp, color = Color(0xFF1E8449))
                        } else if (room.online && room.idleRemaining != null) {
                            Spacer(Modifier.height(6.dp))
                            val m = room.idleRemaining / 60
                            val s = room.idleRemaining % 60
                            Text("自動停止まで $m:${"%02d".format(s)}（無人中は消費なし）", fontSize = 13.sp, color = Color(0xFFD35400))
                        }

                        Spacer(Modifier.height(14.dp))
                        Surface(
                            onClick = {
                                val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                                cm.setPrimaryClip(ClipData.newPlainText("addr", "${room.host}:${room.port}"))
                                Toast.makeText(ctx, "アドレスをコピーしました", Toast.LENGTH_SHORT).show()
                            },
                            shape = RoundedCornerShape(12.dp),
                            color = MaterialTheme.colorScheme.surfaceContainerHighest,
                            modifier = Modifier.fillMaxWidth()
                        ) {
                            Row(
                                modifier = Modifier.padding(12.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween
                            ) {
                                Text("${room.host}:${room.port}", fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold)
                                Icon(Icons.Default.ContentCopy, contentDescription = "コピー", modifier = Modifier.size(18.dp))
                            }
                        }

                        Spacer(Modifier.height(14.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.fillMaxWidth()) {
                            if (!room.online) {
                                Button(
                                    onClick = {
                                        scope.launch {
                                            val (ok, err) = ZelriaApi.serverAction(email, room.slug, "start")
                                            Toast.makeText(ctx, if (ok) "起動を開始しました" else err, Toast.LENGTH_SHORT).show()
                                            onRefresh()
                                        }
                                    },
                                    modifier = Modifier.weight(1f),
                                    shape = RoundedCornerShape(14.dp)
                                ) {
                                    Text("開始", fontWeight = FontWeight.Bold)
                                }
                            } else {
                                FilledTonalButton(
                                    onClick = {
                                        scope.launch {
                                            ZelriaApi.serverAction(email, room.slug, "restart")
                                            Toast.makeText(ctx, "再起動しています…", Toast.LENGTH_SHORT).show()
                                            onRefresh()
                                        }
                                    },
                                    modifier = Modifier.weight(1f),
                                    shape = RoundedCornerShape(14.dp)
                                ) {
                                    Text("再起動")
                                }
                                Button(
                                    onClick = {
                                        scope.launch {
                                            ZelriaApi.serverAction(email, room.slug, "stop")
                                            Toast.makeText(ctx, "停止しました", Toast.LENGTH_SHORT).show()
                                            onRefresh()
                                        }
                                    },
                                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
                                    modifier = Modifier.weight(1f),
                                    shape = RoundedCornerShape(14.dp)
                                ) {
                                    Text("停止")
                                }
                            }
                        }
                        Spacer(Modifier.height(10.dp))
                        FilledTonalButton(
                            onClick = {
                                val mcUri = "minecraft://?addExternalServer=${Uri.encode(room.name)}|${room.host}:${room.port}"
                                try {
                                    ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(mcUri)))
                                } catch (_: Exception) {
                                    Toast.makeText(ctx, "Minecraft 統合版アプリが見つかりません", Toast.LENGTH_SHORT).show()
                                }
                            },
                            modifier = Modifier.fillMaxWidth(),
                            shape = RoundedCornerShape(14.dp)
                        ) {
                            Icon(Icons.Default.PlayArrow, contentDescription = null)
                            Spacer(Modifier.width(6.dp))
                            Text("マイクラで参加（自動追加）", fontWeight = FontWeight.Bold)
                        }
                    }
                }
            }

            // コンソールを開く / 部屋の詳細（技術情報） / サーバー設定ボタン
            item {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Surface(
                        onClick = { subPage = "console" },
                        shape = RoundedCornerShape(18.dp),
                        tonalElevation = 2.dp,
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Row(
                            modifier = Modifier.padding(16.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Box(
                                modifier = Modifier.size(40.dp).clip(CircleShape)
                                    .background(MaterialTheme.colorScheme.primaryContainer),
                                contentAlignment = Alignment.Center
                            ) {
                                Icon(Icons.Default.Terminal, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                            }
                            Spacer(Modifier.width(14.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text("コンソールを開く", fontWeight = FontWeight.Bold, fontSize = 15.sp)
                                Text("サーバーログをリアルタイム表示", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null)
                        }
                    }

                    Surface(
                        onClick = { subPage = "tech" },
                        shape = RoundedCornerShape(18.dp),
                        tonalElevation = 2.dp,
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Row(
                            modifier = Modifier.padding(16.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Box(
                                modifier = Modifier.size(40.dp).clip(CircleShape)
                                    .background(MaterialTheme.colorScheme.secondaryContainer),
                                contentAlignment = Alignment.Center
                            ) {
                                Icon(Icons.Default.Info, contentDescription = null, tint = MaterialTheme.colorScheme.secondary)
                            }
                            Spacer(Modifier.width(14.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text("部屋の詳細情報", fontWeight = FontWeight.Bold, fontSize = 15.sp)
                                Text("データセンター・ラック・機番・各種ID", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null)
                        }
                    }

                    Surface(
                        onClick = { showOptionsDialog = true },
                        shape = RoundedCornerShape(18.dp),
                        tonalElevation = 2.dp,
                        modifier = Modifier.fillMaxWidth()
                    ) {
                        Row(
                            modifier = Modifier.padding(16.dp),
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Box(
                                modifier = Modifier.size(40.dp).clip(CircleShape)
                                    .background(MaterialTheme.colorScheme.tertiaryContainer),
                                contentAlignment = Alignment.Center
                            ) {
                                Icon(Icons.Default.Settings, contentDescription = null, tint = MaterialTheme.colorScheme.tertiary)
                            }
                            Spacer(Modifier.width(14.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text("サーバー設定", fontWeight = FontWeight.Bold, fontSize = 15.sp)
                                Text("サーバー名・ゲームモード・最大人数", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null)
                        }
                    }
                }
            }

            // 部屋のジェム投入カード
            item {
                ElevatedCard(shape = RoundedCornerShape(24.dp), modifier = Modifier.fillMaxWidth()) {
                    Column(modifier = Modifier.padding(20.dp)) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically
                        ) {
                            Text("部屋のジェム", fontWeight = FontWeight.Bold, fontSize = 16.sp)
                            Text(
                                "${"%.1f".format(room.roomGems)} 💎",
                                fontWeight = FontWeight.Black,
                                fontSize = 18.sp,
                                color = MaterialTheme.colorScheme.primary
                            )
                        }
                        Spacer(Modifier.height(4.dp))
                        Text(
                            "プレイ中のみ消費（1時間 = 1ジェム）。保有残高: $walletGems 💎",
                            fontSize = 12.sp,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                        Spacer(Modifier.height(12.dp))
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedTextField(
                                value = depositInput,
                                onValueChange = { depositInput = it.filter { ch -> ch.isDigit() } },
                                label = { Text("投入数") },
                                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                                singleLine = true,
                                modifier = Modifier.weight(1f),
                                shape = RoundedCornerShape(12.dp)
                            )
                            Button(
                                onClick = {
                                    val amt = depositInput.toIntOrNull() ?: 0
                                    if (amt < 1 || amt > walletGems) {
                                        Toast.makeText(ctx, "1〜$walletGems の間で入力してください", Toast.LENGTH_SHORT).show()
                                    } else {
                                        confirmDepositAmt = amt
                                    }
                                },
                                shape = RoundedCornerShape(12.dp),
                                modifier = Modifier.height(52.dp)
                            ) {
                                Text("投入")
                            }
                        }
                        Spacer(Modifier.height(8.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            listOf(1, 5, 10).forEach { p ->
                                AssistChip(onClick = { depositInput = p.toString() }, label = { Text("+$p") })
                            }
                            AssistChip(
                                onClick = { depositInput = walletGems.coerceAtLeast(1).toString() },
                                label = { Text("全部") }
                            )
                        }
                    }
                }
            }
        }
    }

    confirmDepositAmt?.let { amt ->
        AlertDialog(
            onDismissRequest = { confirmDepositAmt = null },
            title = { Text("ジェム投入の確認") },
            text = {
                Text("${room.name}（${room.room}号室）に $amt ジェムを投入しますか？\n\n部屋残高: ${"%.1f".format(room.roomGems)} → ${"%.1f".format(room.roomGems + amt)}\n保有残高: $walletGems → ${walletGems - amt}")
            },
            confirmButton = {
                Button(onClick = {
                    confirmDepositAmt = null
                    scope.launch {
                        val (_, msg) = ZelriaApi.depositRoomGems(email, room.slug, amt)
                        Toast.makeText(ctx, msg, Toast.LENGTH_SHORT).show()
                        onRefresh()
                    }
                }) { Text("投入を確定") }
            },
            dismissButton = {
                TextButton(onClick = { confirmDepositAmt = null }) { Text("キャンセル") }
            }
        )
    }

    if (confirmDelete) {
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text("部屋を削除しますか？") },
            text = { Text("${room.name} を削除すると元に戻せません。") },
            confirmButton = {
                Button(
                    colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
                    onClick = {
                        confirmDelete = false
                        scope.launch {
                            ZelriaApi.deleteRoom(email, room.slug)
                            Toast.makeText(ctx, "削除しました", Toast.LENGTH_SHORT).show()
                            onDeleted()
                        }
                    }
                ) { Text("削除") }
            },
            dismissButton = {
                TextButton(onClick = { confirmDelete = false }) { Text("キャンセル") }
            }
        )
    }

    if (showOptionsDialog) {
        RoomOptionsDialog(
            slug = room.slug,
            onDismiss = { showOptionsDialog = false },
            onSaved = {
                showOptionsDialog = false
                onRefresh()
            }
        )
    }
}

@Composable
fun RoomOptionsDialog(slug: String, onDismiss: () -> Unit, onSaved: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var name by remember { mutableStateOf("マイサーバー") }
    var gamemode by remember { mutableStateOf("Survival") }
    var maxPlayers by remember { mutableStateOf("20") }

    LaunchedEffect(slug) {
        val opts = ZelriaApi.getOptions(slug)
        name = opts.serverName
        gamemode = opts.defaultGamemode
        maxPlayers = opts.maxPlayers.toString()
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("サーバー設定") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("サーバー名") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf("Survival" to "サバイバル", "Creative" to "クリエイティブ").forEach { (key, label) ->
                        FilterChip(
                            selected = gamemode.equals(key, ignoreCase = true),
                            onClick = { gamemode = key },
                            label = { Text(label, fontSize = 12.sp) }
                        )
                    }
                }
                OutlinedTextField(
                    value = maxPlayers,
                    onValueChange = { maxPlayers = it.filter { ch -> ch.isDigit() } },
                    label = { Text("最大人数") },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
            }
        },
        confirmButton = {
            Button(onClick = {
                scope.launch {
                    val mp = maxPlayers.toIntOrNull()?.coerceIn(1, 1000) ?: 20
                    ZelriaApi.saveOptions(slug, name.trim().ifEmpty { "マイサーバー" }, gamemode, mp)
                    Toast.makeText(ctx, "設定を保存しました（再起動で反映）", Toast.LENGTH_SHORT).show()
                    onSaved()
                }
            }) { Text("保存") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("キャンセル") }
        }
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RoomConsoleScreen(room: RoomInfo, onBack: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var logs by remember { mutableStateOf<List<String>>(emptyList()) }
    var cmdInput by remember { mutableStateOf("") }

    LaunchedEffect(room.slug) {
        while (true) {
            logs = ZelriaApi.getLogs(room.slug)
            delay(2000)
        }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("コンソール — ${room.room}号室") },
            navigationIcon = {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "戻る")
                }
            }
        )
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            listOf(
                "time set day" to "昼にする",
                "time set night" to "夜にする",
                "weather clear" to "晴れにする",
                "list" to "プレイヤー"
            ).forEach { (cmd, label) ->
                AssistChip(
                    onClick = {
                        scope.launch {
                            val out = ZelriaApi.sendCommand(room.slug, cmd)
                            if (out.isNotBlank()) Toast.makeText(ctx, out, Toast.LENGTH_SHORT).show()
                            logs = ZelriaApi.getLogs(room.slug)
                        }
                    },
                    label = { Text(label, fontSize = 12.sp) }
                )
            }
        }
        Box(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 6.dp)
                .clip(RoundedCornerShape(16.dp))
                .background(Color(0xFF141B22))
                .padding(14.dp)
        ) {
            if (logs.isEmpty()) {
                Text(
                    "ログを読み込んでいます…",
                    color = Color(0xFF94A3B8),
                    fontFamily = FontFamily.Monospace,
                    fontSize = 12.sp
                )
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    verticalArrangement = Arrangement.spacedBy(4.dp)
                ) {
                    items(logs) { line ->
                        Text(
                            text = line,
                            color = Color(0xFFE2E8F0),
                            fontFamily = FontFamily.Monospace,
                            fontSize = 12.sp,
                            lineHeight = 17.sp
                        )
                    }
                }
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth().padding(12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp)
        ) {
            OutlinedTextField(
                value = cmdInput,
                onValueChange = { cmdInput = it },
                placeholder = { Text("コマンド (例: time set day)") },
                singleLine = true,
                modifier = Modifier.weight(1f),
                shape = RoundedCornerShape(14.dp)
            )
            Button(
                onClick = {
                    val c = cmdInput.trim()
                    if (c.isEmpty()) return@Button
                    cmdInput = ""
                    scope.launch {
                        val out = ZelriaApi.sendCommand(room.slug, c)
                        if (out.isNotBlank()) Toast.makeText(ctx, out, Toast.LENGTH_SHORT).show()
                        logs = ZelriaApi.getLogs(room.slug)
                    }
                },
                shape = RoundedCornerShape(14.dp),
                modifier = Modifier.height(52.dp)
            ) { Text("送信") }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun RoomTechDetailScreen(room: RoomInfo, onBack: () -> Unit) {
    val ctx = LocalContext.current
    val techId = "zelria-room-${room.slug}.service"
    val identId = "ZEL-${room.slug.uppercase()}-${room.room}"
    val items = listOf(
        "データセンター" to "SDJ",
        "ラック" to "SDJ-R01",
        "機番" to "N1-0180",
        "部屋ID" to "${room.room}号室 (RM-${room.room})",
        "識別ID" to identId,
        "技術ID" to techId,
        "ソフトウェア" to "${softwareLabel(room.software)} ${room.version}",
        "接続アドレス" to "${room.host}:${room.port}",
        "ポート番号" to room.port.toString()
    )

    Column(modifier = Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text("部屋の詳細情報") },
            navigationIcon = {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "戻る")
                }
            }
        )
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            items(items) { (label, value) ->
                Surface(
                    onClick = {
                        val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                        cm.setPrimaryClip(ClipData.newPlainText(label, value))
                        Toast.makeText(ctx, "$label をコピーしました", Toast.LENGTH_SHORT).show()
                    },
                    shape = RoundedCornerShape(16.dp),
                    tonalElevation = 2.dp,
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Column(modifier = Modifier.padding(horizontal = 18.dp, vertical = 14.dp)) {
                        Text(label, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Spacer(Modifier.height(3.dp))
                        Text(
                            value,
                            fontSize = 16.sp,
                            fontWeight = FontWeight.Bold,
                            fontFamily = FontFamily.Monospace
                        )
                    }
                }
            }
        }
    }
}

@Composable
fun GemsTabScreen(
    email: String,
    gemUser: GemUser,
    onShowRewardAd: (() -> Unit) -> Unit,
    onRefresh: () -> Unit
) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp)
    ) {
        item {
            Card(
                shape = RoundedCornerShape(24.dp),
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.primaryContainer),
                modifier = Modifier.fillMaxWidth()
            ) {
                Column(modifier = Modifier.padding(22.dp)) {
                    Text("保有ジェム", fontSize = 13.sp)
                    Text("${gemUser.gems} 💎", fontSize = 36.sp, fontWeight = FontWeight.Black)
                    Spacer(Modifier.height(14.dp))
                    Button(
                        onClick = {
                            onShowRewardAd {
                                scope.launch {
                                    val (_, msg) = ZelriaApi.claimAndroidReward(email)
                                    Toast.makeText(ctx, msg, Toast.LENGTH_SHORT).show()
                                    onRefresh()
                                }
                            }
                        },
                        modifier = Modifier.fillMaxWidth().height(52.dp),
                        shape = RoundedCornerShape(16.dp)
                    ) {
                        Icon(Icons.Default.PlayArrow, contentDescription = null)
                        Spacer(Modifier.width(8.dp))
                        Text("動画を見て +20 💎（アプリ限定2倍）", fontWeight = FontWeight.Bold)
                    }
                    Spacer(Modifier.height(6.dp))
                    Text(
                        "本日 ${gemUser.adCount} / 8 回受取済み（クールダウン60秒）",
                        fontSize = 12.sp,
                        color = MaterialTheme.colorScheme.onSurfaceVariant
                    )
                }
            }
        }

        item {
            Text("スペック・機能ブースト", fontWeight = FontWeight.Bold, fontSize = 16.sp)
        }

        val boosts = listOf(
            Triple("boost_mem", "メモリ増量（+256MB / 24h）", "現在 ${gemUser.memMb}MB · 20 💎"),
            Triple("boost_backup", "バックアップ枠追加（+1枠）", "現在 ${gemUser.backupSlots}枠 · 50 💎"),
            Triple("boost_grace", "自動削除猶予延長（+7日）", "現在 ${gemUser.graceDays}日 · 15 💎")
        )
        items(boosts) { (key, title, sub) ->
            Surface(
                shape = RoundedCornerShape(18.dp),
                tonalElevation = 2.dp,
                modifier = Modifier.fillMaxWidth()
            ) {
                Row(
                    modifier = Modifier.padding(16.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(title, fontWeight = FontWeight.Bold)
                        Text(sub, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    FilledTonalButton(onClick = {
                        scope.launch {
                            val (_, msg) = ZelriaApi.spendGem(email, key)
                            Toast.makeText(ctx, msg, Toast.LENGTH_SHORT).show()
                            onRefresh()
                        }
                    }) { Text("適用") }
                }
            }
        }
    }
}

@Composable
fun AccountTabScreen(email: String, roomCount: Int, gems: Int, onLogout: () -> Unit) {
    val ctx = LocalContext.current
    Column(
        modifier = Modifier.fillMaxSize().padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        ElevatedCard(shape = RoundedCornerShape(24.dp), modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(20.dp)) {
                Text("ログイン中のアカウント", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.height(4.dp))
                Text(email, fontSize = 17.sp, fontWeight = FontWeight.Bold)
                Spacer(Modifier.height(10.dp))
                Text("作成済みの部屋: $roomCount / 5　|　保有ジェム: $gems 💎", fontSize = 13.sp)
            }
        }
        FilledTonalButton(
            onClick = {
                ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://zelria.net/guides")))
            },
            modifier = Modifier.fillMaxWidth().height(48.dp),
            shape = RoundedCornerShape(14.dp)
        ) {
            Text("接続ガイド記事を見る（Web）")
        }
        OutlinedButton(
            onClick = onLogout,
            modifier = Modifier.fillMaxWidth().height(48.dp),
            shape = RoundedCornerShape(14.dp)
        ) {
            Text("ログアウト", color = MaterialTheme.colorScheme.error)
        }
    }
}

@Composable
fun CreateRoomDialog(
    onDismiss: () -> Unit,
    onCreate: (String, String, String) -> Unit
) {
    var name by remember { mutableStateOf("マイサーバー") }
    var software by remember { mutableStateOf("bedrock_bds") }
    val version = when (software) {
        "bedrock_bds" -> "1.26.70"
        "java_paper" -> "26.4"
        else -> "26.4"
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("新しい部屋を作成") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("サーバー名") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
                Text("エディション", fontWeight = FontWeight.Bold, fontSize = 13.sp)
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    listOf(
                        Triple("bedrock_bds", "統合版 (公式 BDS)", "1.26.70"),
                        Triple("java_paper", "Java版 (Paper)", "26.4"),
                        Triple("crossplay_geyser", "クロスプレイ (Geyser)", "26.4 + Bedrock")
                    ).forEach { (key, label, ver) ->
                        Surface(
                            onClick = { software = key },
                            shape = RoundedCornerShape(12.dp),
                            color = if (software == key) MaterialTheme.colorScheme.primaryContainer
                            else MaterialTheme.colorScheme.surfaceContainer,
                            modifier = Modifier.fillMaxWidth()
                        ) {
                            Row(
                                modifier = Modifier.padding(12.dp),
                                horizontalArrangement = Arrangement.SpaceBetween
                            ) {
                                Text(label, fontWeight = FontWeight.Bold, fontSize = 14.sp)
                                Text(ver, fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            Button(onClick = { onCreate(name.trim().ifEmpty { "マイサーバー" }, software, version) }) {
                Text("作成する")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("キャンセル") }
        }
    )
}

private fun ticketStatusLabel(st: String): Pair<String, Color> = when (st) {
    "answered" -> "返信あり" to Color(0xFF1E8449)
    "closed" -> "解決済み" to Color(0xFF64748B)
    else -> "対応中" to Color(0xFFD35400)
}

@Composable
fun SupportTicketsScreen(
    tickets: List<SupportTicket>,
    onOpenTicket: (SupportTicket) -> Unit,
    onCreateClick: () -> Unit
) {
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        if (tickets.isEmpty()) {
            item {
                ElevatedCard(shape = RoundedCornerShape(24.dp), modifier = Modifier.fillMaxWidth()) {
                    Column(
                        modifier = Modifier.padding(28.dp).fillMaxWidth(),
                        horizontalAlignment = Alignment.CenterHorizontally
                    ) {
                        Icon(
                            Icons.Default.SupportAgent,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.size(44.dp)
                        )
                        Spacer(Modifier.height(12.dp))
                        Text("サポートチケットはまだありません", fontSize = 17.sp, fontWeight = FontWeight.Bold)
                        Spacer(Modifier.height(6.dp))
                        Text(
                            "接続エラー・ジェム・不具合などお気軽にチケットを作成してください",
                            fontSize = 13.sp,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                        Spacer(Modifier.height(16.dp))
                        Button(onClick = onCreateClick, shape = RoundedCornerShape(14.dp)) {
                            Text("チケットを作成する")
                        }
                    }
                }
            }
        } else {
            items(tickets, key = { it.id }) { t ->
                val (stLabel, stColor) = ticketStatusLabel(t.status)
                Surface(
                    onClick = { onOpenTicket(t) },
                    shape = RoundedCornerShape(18.dp),
                    tonalElevation = 2.dp,
                    modifier = Modifier.fillMaxWidth()
                ) {
                    Row(
                        modifier = Modifier.padding(16.dp),
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Row(
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Text(
                                    t.id,
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 12.sp,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                                Text(
                                    stLabel,
                                    fontSize = 11.sp,
                                    fontWeight = FontWeight.Bold,
                                    color = stColor
                                )
                                Text(
                                    t.category,
                                    fontSize = 11.sp,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                            }
                            Spacer(Modifier.height(4.dp))
                            Text(t.subject, fontWeight = FontWeight.Bold, fontSize = 15.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            if (t.room.isNotBlank()) {
                                Text("対象: ${t.room}", fontSize = 12.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                        Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null)
                    }
                }
            }
        }
        item { Spacer(Modifier.height(72.dp)) }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TicketDetailScreen(
    email: String,
    ticket: SupportTicket,
    onBack: () -> Unit,
    onRefresh: () -> Unit
) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var replyText by remember { mutableStateOf("") }
    val (stLabel, stColor) = ticketStatusLabel(ticket.status)

    Column(modifier = Modifier.fillMaxSize()) {
        TopAppBar(
            title = {
                Column {
                    Text(ticket.subject, fontSize = 16.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text("${ticket.id} · $stLabel · ${ticket.category}", fontSize = 11.sp, color = stColor)
                }
            },
            navigationIcon = {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "戻る")
                }
            },
            actions = {
                if (ticket.status != "closed") {
                    TextButton(onClick = {
                        scope.launch {
                            ZelriaApi.closeTicket(email, ticket.id)
                            Toast.makeText(ctx, "チケットを解決済みにしました", Toast.LENGTH_SHORT).show()
                            onRefresh()
                        }
                    }) { Text("解決済み") }
                }
            }
        )

        LazyColumn(
            modifier = Modifier.weight(1f).fillMaxWidth(),
            contentPadding = PaddingValues(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            items(ticket.messages) { msg ->
                val isUser = msg.sender == "user"
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = if (isUser) Arrangement.End else Arrangement.Start
                ) {
                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        color = if (isUser) MaterialTheme.colorScheme.primaryContainer
                        else MaterialTheme.colorScheme.surfaceContainerHighest,
                        modifier = Modifier.widthIn(max = 290.dp)
                    ) {
                        Column(modifier = Modifier.padding(12.dp)) {
                            Text(
                                if (isUser) "あなた" else "Zelria サポート",
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Bold,
                                color = MaterialTheme.colorScheme.onSurfaceVariant
                            )
                            Spacer(Modifier.height(4.dp))
                            Text(msg.text, fontSize = 14.sp)
                        }
                    }
                }
            }
        }

        if (ticket.status != "closed") {
            Row(
                modifier = Modifier.fillMaxWidth().padding(12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                OutlinedTextField(
                    value = replyText,
                    onValueChange = { replyText = it },
                    placeholder = { Text("返信を入力…") },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(14.dp)
                )
                Button(
                    onClick = {
                        val txt = replyText.trim()
                        if (txt.isEmpty()) return@Button
                        replyText = ""
                        scope.launch {
                            ZelriaApi.replyTicket(email, ticket.id, txt)
                            onRefresh()
                        }
                    },
                    shape = RoundedCornerShape(14.dp),
                    modifier = Modifier.height(52.dp)
                ) { Text("送信") }
            }
        }
    }
}

@Composable
fun CreateTicketDialog(
    rooms: List<RoomInfo>,
    onDismiss: () -> Unit,
    onCreate: (String, String, String, String) -> Unit
) {
    var category by remember { mutableStateOf("接続エラー") }
    var subject by remember { mutableStateOf("") }
    var roomLabel by remember { mutableStateOf(rooms.firstOrNull()?.let { "${it.name} (${it.room}号室)" } ?: "") }
    var message by remember { mutableStateOf("") }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("新規サポートチケット") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Row(
                    modifier = Modifier.horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    listOf("接続エラー", "ジェム・報酬", "サーバー不具合", "その他").forEach { cat ->
                        FilterChip(
                            selected = category == cat,
                            onClick = { category = cat },
                            label = { Text(cat, fontSize = 12.sp) }
                        )
                    }
                }
                OutlinedTextField(
                    value = subject,
                    onValueChange = { subject = it },
                    label = { Text("件名") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
                OutlinedTextField(
                    value = roomLabel,
                    onValueChange = { roomLabel = it },
                    label = { Text("対象の部屋（任意）") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth()
                )
                OutlinedTextField(
                    value = message,
                    onValueChange = { message = it },
                    label = { Text("お問い合わせ内容") },
                    minLines = 3,
                    maxLines = 5,
                    modifier = Modifier.fillMaxWidth()
                )
            }
        },
        confirmButton = {
            Button(onClick = { onCreate(subject.trim(), category, roomLabel.trim(), message.trim()) }) {
                Text("送信する")
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("キャンセル") }
        }
    )
}
