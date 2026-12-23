package net.zelria.app

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

data class RoomInfo(
    val slug: String,
    val name: String,
    val host: String,
    val port: Int,
    val room: Int,
    val software: String,
    val version: String,
    val online: Boolean,
    val sleeping: Boolean,
    val roomGems: Double,
    val playersOnline: Int,
    val idleRemaining: Int?
)

data class GemUser(
    val gems: Int,
    val adCount: Int,
    val memMb: Int,
    val backupSlots: Int,
    val graceDays: Int
)

data class TicketMessage(
    val sender: String,
    val text: String,
    val at: Long
)

data class SupportTicket(
    val id: String,
    val subject: String,
    val category: String,
    val room: String,
    val status: String,
    val messages: List<TicketMessage>
)

data class RoomOptions(
    val serverName: String,
    val defaultGamemode: String,
    val maxPlayers: Int
)

object ZelriaApi {
    private const val BASE = "https://zelria.net"
    const val APP_REWARD_KEY = "zelria_admob_2026"

    private fun enc(s: String): String = URLEncoder.encode(s, "UTF-8")

    private suspend fun request(method: String, path: String, body: String? = null): JSONObject =
        withContext(Dispatchers.IO) {
            try {
                val conn = (URL("$BASE$path").openConnection() as HttpURLConnection).apply {
                    requestMethod = method
                    connectTimeout = 8000
                    readTimeout = 10000
                    setRequestProperty("Accept", "application/json")
                    if (body != null) {
                        doOutput = true
                        setRequestProperty("Content-Type", "application/json; charset=utf-8")
                    }
                }
                if (body != null) {
                    conn.outputStream.use { it.write(body.toByteArray(Charsets.UTF_8)) }
                }
                val stream = if (conn.responseCode in 200..299) conn.inputStream else conn.errorStream
                val text = stream?.bufferedReader()?.readText().orEmpty()
                if (text.isBlank()) JSONObject() else JSONObject(text)
            } catch (e: Exception) {
                JSONObject().put("ok", false).put("error", e.message ?: "通信エラー")
            }
        }

    suspend fun verifyGoogleToken(idToken: String): Pair<Boolean, String> {
        val j = request("POST", "/api/auth/google-token", JSONObject().put("id_token", idToken).toString())
        return if (j.optBoolean("ok")) true to j.optString("email")
        else false to j.optString("error", "ログインに失敗しました")
    }

    suspend fun registerEmail(email: String): Pair<Boolean, String> {
        val j = request("POST", "/api/register", JSONObject().put("email", email).toString())
        return if (j.optBoolean("ok")) true to j.optString("email")
        else false to j.optString("error", "メールアドレスを確認してください")
    }

    suspend fun getRooms(email: String): List<RoomInfo> {
        val j = request("GET", "/api/rooms?email=${enc(email)}")
        val arr = j.optJSONArray("rooms") ?: return emptyList()
        return (0 until arr.length()).map { i -> parseRoom(arr.getJSONObject(i)) }
    }

    suspend fun getRoom(email: String, slug: String): RoomInfo? {
        val j = request("GET", "/api/my-server?email=${enc(email)}&slug=${enc(slug)}")
        if (!j.optBoolean("exists")) return null
        return parseRoom(j)
    }

    private fun parseRoom(o: JSONObject): RoomInfo = RoomInfo(
        slug = o.optString("slug"),
        name = o.optString("name", "マイサーバー"),
        host = o.optString("host", "n1.addns.net"),
        port = o.optInt("port", 20000),
        room = o.optInt("room", 101),
        software = o.optString("software", "bedrock_bds"),
        version = o.optString("version", "1.26.70"),
        online = o.optBoolean("online", false),
        sleeping = o.optBoolean("sleeping", false),
        roomGems = o.optDouble("room_gems", 0.0),
        playersOnline = o.optInt("players_online", 0),
        idleRemaining = if (o.isNull("idle_remaining")) null else o.optInt("idle_remaining")
    )

    suspend fun createRoom(email: String, name: String, software: String, version: String): Pair<Boolean, String> {
        val payload = JSONObject()
            .put("name", name)
            .put("software", software)
            .put("version", version)
            .toString()
        val j = request("POST", "/api/create-room?email=${enc(email)}", payload)
        return if (j.optBoolean("exists")) true to j.optString("slug")
        else false to j.optString("error", "作成できませんでした")
    }

    suspend fun deleteRoom(email: String, slug: String): Boolean {
        val j = request("POST", "/api/delete-room?email=${enc(email)}&slug=${enc(slug)}")
        return j.optBoolean("ok")
    }

    suspend fun serverAction(email: String, slug: String, action: String): Pair<Boolean, String> {
        val j = request("POST", "/api/server/$action?email=${enc(email)}&slug=${enc(slug)}")
        return j.optBoolean("ok") to j.optString("error", "")
    }

    suspend fun getLogs(slug: String): List<String> {
        val j = request("GET", "/api/logs?slug=${enc(slug)}")
        val arr = j.optJSONArray("lines") ?: return emptyList()
        return (0 until arr.length()).map { arr.optString(it) }
    }

    suspend fun getGems(email: String): GemUser {
        val j = request("GET", "/api/gems?email=${enc(email)}")
        val u = j.optJSONObject("user") ?: JSONObject()
        return GemUser(
            gems = u.optInt("gems", 0),
            adCount = u.optInt("ad_count", 0),
            memMb = u.optInt("mem_mb", 512),
            backupSlots = u.optInt("backup_slots", 1),
            graceDays = u.optInt("grace_days", 7)
        )
    }

    suspend fun claimAndroidReward(email: String): Pair<Boolean, String> {
        val j = request(
            "POST",
            "/api/gems/reward?email=${enc(email)}&source=android&app_key=${enc(APP_REWARD_KEY)}"
        )
        return if (j.optBoolean("ok")) true to "+${j.optInt("amount", 20)} ジェム獲得しました！"
        else false to j.optString("error", "受け取れません")
    }

    suspend fun depositRoomGems(email: String, slug: String, amount: Int): Pair<Boolean, String> {
        val j = request(
            "POST",
            "/api/room/deposit?email=${enc(email)}&slug=${enc(slug)}",
            JSONObject().put("amount", amount).toString()
        )
        return if (j.optBoolean("ok")) true to j.optString("message", "投入しました")
        else false to j.optString("error", "投入できませんでした")
    }

    suspend fun spendGem(email: String, item: String): Pair<Boolean, String> {
        val j = request(
            "POST",
            "/api/gems/spend?email=${enc(email)}",
            JSONObject().put("item", item).toString()
        )
        return if (j.optBoolean("ok")) true to j.optString("message", "適用しました")
        else false to j.optString("error", "ジェムが足りません")
    }

    private fun parseTicket(o: JSONObject): SupportTicket {
        val msgsArr = o.optJSONArray("messages")
        val msgs = if (msgsArr != null) {
            (0 until msgsArr.length()).map { i ->
                val m = msgsArr.getJSONObject(i)
                TicketMessage(
                    sender = m.optString("sender", "user"),
                    text = m.optString("text", ""),
                    at = m.optLong("at", 0L)
                )
            }
        } else emptyList()
        return SupportTicket(
            id = o.optString("id"),
            subject = o.optString("subject"),
            category = o.optString("category", "その他"),
            room = o.optString("room", ""),
            status = o.optString("status", "open"),
            messages = msgs
        )
    }

    suspend fun getTickets(email: String): List<SupportTicket> {
        val j = request("GET", "/api/tickets?email=${enc(email)}")
        val arr = j.optJSONArray("tickets") ?: return emptyList()
        return (0 until arr.length()).map { parseTicket(arr.getJSONObject(it)) }
    }

    suspend fun createTicket(
        email: String,
        subject: String,
        category: String,
        room: String,
        message: String
    ): Pair<Boolean, String> {
        val body = JSONObject()
            .put("subject", subject)
            .put("category", category)
            .put("room", room)
            .put("message", message)
            .toString()
        val j = request("POST", "/api/tickets/create?email=${enc(email)}", body)
        return if (j.optBoolean("ok")) true to j.optJSONObject("ticket")?.optString("id").orEmpty()
        else false to j.optString("error", "作成できませんでした")
    }

    suspend fun replyTicket(email: String, id: String, message: String): Boolean {
        val j = request(
            "POST",
            "/api/tickets/reply?email=${enc(email)}&id=${enc(id)}",
            JSONObject().put("message", message).toString()
        )
        return j.optBoolean("ok")
    }

    suspend fun closeTicket(email: String, id: String): Boolean {
        val j = request("POST", "/api/tickets/close?email=${enc(email)}&id=${enc(id)}")
        return j.optBoolean("ok")
    }

    suspend fun getOptions(slug: String): RoomOptions {
        val j = request("GET", "/api/options?slug=${enc(slug)}")
        return RoomOptions(
            serverName = j.optString("server_name", "マイサーバー"),
            defaultGamemode = j.optString("default_gamemode", "Survival"),
            maxPlayers = j.optInt("max_players", 20)
        )
    }

    suspend fun saveOptions(slug: String, serverName: String, gamemode: String, maxPlayers: Int): Boolean {
        val body = JSONObject()
            .put("server_name", serverName)
            .put("default_gamemode", gamemode)
            .put("max_players", maxPlayers)
            .toString()
        val j = request("POST", "/api/options?slug=${enc(slug)}", body)
        return j.optBoolean("ok")
    }

    suspend fun sendCommand(slug: String, cmd: String): String {
        val j = request("POST", "/api/command?slug=${enc(slug)}", cmd)
        return j.optString("output", "")
    }
}
