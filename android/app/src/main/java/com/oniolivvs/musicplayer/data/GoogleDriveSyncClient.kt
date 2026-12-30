package com.oniolivvs.musicplayer.data

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Base64
import com.oniolivvs.musicplayer.BuildConfig
import com.oniolivvs.musicplayer.model.GoogleDriveTokens
import com.oniolivvs.musicplayer.model.SyncSnapshot
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import okhttp3.FormBody
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.BufferedReader
import java.io.IOException
import java.io.InputStreamReader
import java.net.InetAddress
import java.net.ServerSocket
import java.net.URLDecoder
import java.net.URLEncoder
import java.security.MessageDigest
import java.util.UUID
import java.util.concurrent.atomic.AtomicReference

data class GoogleDriveSyncOutcome(
    val merged: SyncSnapshot,
    val updatedTokens: GoogleDriveTokens,
    val folderId: String,
    val folderName: String,
    val summary: String,
)

/**
 * Direct Google Drive OAuth 2.0 (PKCE loopback) + Drive v3 JSON sync for Music Player Android.
 *
 * Uses minimal `drive.file` scope so Music Player only accesses its own `MusicPlayer-Sync`
 * folder and `music-player-sync.json`, fully wire-compatible with Windows & Linux Desktop.
 */
class GoogleDriveSyncClient(
    private val http: OkHttpClient,
) {
    private val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        isLenient = true
    }
    private val jsonType = "application/json; charset=utf-8".toMediaType()
    private val activeServer = AtomicReference<ServerSocket?>(null)

    fun cancelOAuth() {
        runCatching { activeServer.getAndSet(null)?.close() }
    }

    /**
     * Direct OAuth 2.0 + PKCE (S256) via ephemeral localhost loopback (`http://127.0.0.1:<port>/callback`).
     * Replies immediately with `musicplayer://gdrive-auth` redirect so Music Player returns to foreground
     * BEFORE outbound HTTPS token exchange (avoids Android 14/15 background DNS blocks).
     */
    suspend fun authenticateWithLoopback(
        context: Context,
        configuredClientId: String,
        configuredClientSecret: String?,
    ): Result<GoogleDriveTokens> = withContext(Dispatchers.IO) {
        runCatching {
            val clientId = effectiveClientId(configuredClientId)
            if (clientId.isBlank()) {
                error("Enter a Google OAuth Client ID (Desktop app type) before connecting.")
            }
            val clientSecret = configuredClientSecret?.trim()?.takeIf { it.isNotEmpty() }
                ?: builtinClientSecret().takeIf { it.isNotEmpty() }

            cancelOAuth()
            val server = ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")).apply {
                soTimeout = 300_000
            }
            activeServer.set(server)
            val port = server.localPort
            val redirectUri = "http://127.0.0.1:$port/callback"
            val stateNonce = UUID.randomUUID().toString().replace("-", "")
            val (verifier, challenge) = generatePkcePair()
            val authUrl = buildAuthUrl(clientId, redirectUri, stateNonce, challenge)

            val receivedCode: String = try {
                withContext(Dispatchers.Main) {
                    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(authUrl))
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    context.startActivity(intent)
                }

                var capturedCode: String? = null
                val deadline = System.currentTimeMillis() + 300_000L
                while (System.currentTimeMillis() < deadline && capturedCode == null) {
                    val socket = server.accept()
                    socket.use { client ->
                        client.soTimeout = 5_000
                        val reader = BufferedReader(InputStreamReader(client.getInputStream(), Charsets.UTF_8))
                        val requestLine = reader.readLine().orEmpty()
                        val parsed = parseOAuthCallback(requestLine)
                        if (parsed == null) {
                            writeHttpHtml(client, "404 Not Found", "<h1>404</h1>")
                            return@use
                        }
                        val (code, state, oauthError) = parsed
                        when {
                            !oauthError.isNullOrBlank() -> {
                                val msg = "Google authorization declined: $oauthError"
                                writeHttpHtml(client, "200 OK", buildReturnToAppHtml(errorMessage = msg))
                                error(msg)
                            }
                            state != stateNonce -> {
                                val msg = "Invalid OAuth state (CSRF protection)."
                                writeHttpHtml(client, "200 OK", buildReturnToAppHtml(errorMessage = msg))
                                error(msg)
                            }
                            code.isNullOrBlank() -> {
                                val msg = "Missing Google authorization code."
                                writeHttpHtml(client, "200 OK", buildReturnToAppHtml(errorMessage = msg))
                                error(msg)
                            }
                            else -> {
                                writeHttpHtml(client, "200 OK", buildReturnToAppHtml(errorMessage = null))
                                capturedCode = code
                            }
                        }
                    }
                }
                capturedCode ?: error("Google Drive sign-in timed out. Please try again.")
            } finally {
                if (activeServer.get() === server) activeServer.set(null)
                runCatching { server.close() }
            }

            withTimeoutOrNull(20_000L) {
                appInForeground.first { it }
            }
            delay(400L)

            exchangeCodeForTokensWithRetry(clientId, clientSecret, receivedCode, verifier, redirectUri)
        }
    }

    private fun writeHttpHtml(socket: java.net.Socket, status: String, html: String) {
        val bytes = html.toByteArray(Charsets.UTF_8)
        val header =
            "HTTP/1.1 $status\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: ${bytes.size}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n"
        socket.getOutputStream().apply {
            write(header.toByteArray(Charsets.UTF_8))
            write(bytes)
            flush()
        }
    }

    private suspend fun exchangeCodeForTokensWithRetry(
        clientId: String,
        clientSecret: String?,
        code: String,
        codeVerifier: String,
        redirectUri: String,
    ): GoogleDriveTokens {
        var lastErr: Throwable? = null
        for (attempt in 0 until 6) {
            try {
                return exchangeCodeForTokens(clientId, clientSecret, code, codeVerifier, redirectUri)
            } catch (io: IOException) {
                lastErr = io
                if (attempt < 5) delay(800L * (attempt + 1))
            }
        }
        throw lastErr ?: IOException("Network unavailable while contacting oauth2.googleapis.com")
    }

    private fun exchangeCodeForTokens(
        clientId: String,
        clientSecret: String?,
        code: String,
        codeVerifier: String,
        redirectUri: String,
    ): GoogleDriveTokens {
        val form = FormBody.Builder()
            .add("grant_type", "authorization_code")
            .add("code", code)
            .add("client_id", clientId)
            .add("redirect_uri", redirectUri)
            .add("code_verifier", codeVerifier)
            .apply { if (!clientSecret.isNullOrBlank()) add("client_secret", clientSecret) }
            .build()
        val req = Request.Builder()
            .url(OAUTH_TOKEN_URL)
            .post(form)
            .header("User-Agent", "MusicPlayerAndroid/${BuildConfig.VERSION_NAME}")
            .build()
        return http.newCall(req).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) error("Google OAuth rejected (HTTP ${resp.code}): ${raw.take(160)}")
            val obj = json.parseToJsonElement(raw).jsonObject
            val access = obj["access_token"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                ?: error("Missing access_token in Google response")
            val grantedScope = obj["scope"]?.jsonPrimitive?.contentOrNull
            if (!grantedScope.isNullOrBlank() && !grantedScope.contains("drive.file") && !grantedScope.contains("/auth/drive")) {
                error("Google Drive permission was not checked — retry and allow Google Drive access.")
            }
            val refresh = obj["refresh_token"]?.jsonPrimitive?.contentOrNull.orEmpty()
            val expiresIn = obj["expires_in"]?.jsonPrimitive?.longOrNull ?: 0L
            val expiresAt = if (expiresIn > 0L) (System.currentTimeMillis() / 1000L) + expiresIn else 0L
            val email = fetchDriveUserEmail(access)
            GoogleDriveTokens(accessToken = access, refreshToken = refresh, expiresAt = expiresAt, email = email)
        }
    }

    private fun fetchDriveUserEmail(accessToken: String): String {
        val req = driveRequest("$DRIVE_API_BASE/drive/v3/about?fields=user(emailAddress)", accessToken).build()
        return http.newCall(req).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (resp.code == 403) error(formatDriveApiError(403, raw, "Google Drive access denied"))
            if (!resp.isSuccessful) return@use ""
            runCatching {
                val obj = json.parseToJsonElement(raw).jsonObject
                obj["user"]?.jsonObject?.get("emailAddress")?.jsonPrimitive?.contentOrNull.orEmpty()
            }.getOrDefault("")
        }
    }

    fun ensureValidTokens(
        tokens: GoogleDriveTokens,
        configuredClientId: String,
        configuredClientSecret: String?,
        forceRefresh: Boolean = false,
    ): GoogleDriveTokens {
        val nowSec = System.currentTimeMillis() / 1000L
        val expired = tokens.expiresAt > 0L && nowSec >= tokens.expiresAt - 120L
        if (!forceRefresh && !expired && tokens.accessToken.isNotBlank()) return tokens
        if (tokens.refreshToken.isBlank()) {
            error("Google Drive session expired — click Reconnect to renew access.")
        }
        val clientId = effectiveClientId(configuredClientId)
        if (clientId.isBlank()) error("Missing Google OAuth Client ID to refresh the session.")
        val clientSecret = configuredClientSecret?.trim()?.takeIf { it.isNotEmpty() }
            ?: builtinClientSecret().takeIf { it.isNotEmpty() }

        val form = FormBody.Builder()
            .add("grant_type", "refresh_token")
            .add("refresh_token", tokens.refreshToken)
            .add("client_id", clientId)
            .apply { if (!clientSecret.isNullOrBlank()) add("client_secret", clientSecret) }
            .build()
        val req = Request.Builder()
            .url(OAUTH_TOKEN_URL)
            .post(form)
            .header("User-Agent", "MusicPlayerAndroid/${BuildConfig.VERSION_NAME}")
            .build()
        return http.newCall(req).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) error(parseOAuthRefreshError(resp.code, raw))
            val obj = json.parseToJsonElement(raw).jsonObject
            val access = obj["access_token"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() }
                ?: error("Missing access_token on refresh")
            val nextRefresh = obj["refresh_token"]?.jsonPrimitive?.contentOrNull?.takeIf { it.isNotBlank() } ?: tokens.refreshToken
            val expiresIn = obj["expires_in"]?.jsonPrimitive?.longOrNull ?: 0L
            val expiresAt = if (expiresIn > 0L) (System.currentTimeMillis() / 1000L) + expiresIn else 0L
            val email = tokens.email.ifBlank { runCatching { fetchDriveUserEmail(access) }.getOrDefault("") }
            GoogleDriveTokens(accessToken = access, refreshToken = nextRefresh, expiresAt = expiresAt, email = email)
        }
    }

    // ═══ Google Drive v3 API (folder + direct JSON sync) ═══

    private fun runDriveSyncOnce(
        validTokens: GoogleDriveTokens,
        folderName: String,
        cachedFolderId: String,
        localSnapshot: SyncSnapshot,
        apiBase: String,
    ): GoogleDriveSyncOutcome {
        val cleanName = sanitizeFolderName(folderName)
        val folderId = ensureFolder(validTokens.accessToken, cleanName, cachedFolderId, apiBase)
        val existingFileId = findSyncFile(validTokens.accessToken, folderId, apiBase)
        val remoteSnap = if (existingFileId != null) {
            val raw = downloadFile(validTokens.accessToken, existingFileId, apiBase)
                .removePrefix("\uFEFF")
                .trim()
            if (raw.isBlank()) null else runCatching { json.decodeFromString(SyncSnapshot.serializer(), raw) }.getOrNull()
        } else {
            null
        }
        val merged = if (remoteSnap != null) {
            CloudSyncManager.mergeSnapshots(localSnapshot, remoteSnap)
        } else {
            localSnapshot.copy(updatedAt = System.currentTimeMillis())
        }
        val payload = json.encodeToString(SyncSnapshot.serializer(), merged)
        uploadSyncFile(validTokens.accessToken, folderId, existingFileId, payload, apiBase)
        val summary = "Google Drive: ${merged.playlists.size} playlists · ${merged.online.size} online · ${merged.favorites.global.size} favorites"
        return GoogleDriveSyncOutcome(
            merged = merged,
            updatedTokens = validTokens,
            folderId = folderId,
            folderName = cleanName,
            summary = summary,
        )
    }

    suspend fun syncWithGoogleDrive(
        tokens: GoogleDriveTokens,
        configuredClientId: String,
        configuredClientSecret: String?,
        folderName: String,
        cachedFolderId: String,
        localSnapshot: SyncSnapshot,
        apiBase: String = DRIVE_API_BASE,
    ): Result<GoogleDriveSyncOutcome> = withContext(Dispatchers.IO) {
        runCatching {
            val validTokens = if (apiBase == DRIVE_API_BASE) {
                ensureValidTokens(tokens, configuredClientId, configuredClientSecret, forceRefresh = false)
            } else {
                tokens
            }
            try {
                runDriveSyncOnce(validTokens, folderName, cachedFolderId, localSnapshot, apiBase)
            } catch (err: Exception) {
                if (apiBase == DRIVE_API_BASE && isSessionExpiredError(err.message) && validTokens.refreshToken.isNotBlank()) {
                    val refreshed = ensureValidTokens(validTokens, configuredClientId, configuredClientSecret, forceRefresh = true)
                    runDriveSyncOnce(refreshed, folderName, cachedFolderId, localSnapshot, apiBase)
                } else {
                    throw err
                }
            }
        }
    }

    fun ensureFolder(
        accessToken: String,
        folderName: String,
        cachedFolderId: String,
        apiBase: String = DRIVE_API_BASE,
    ): String {
        val cleanName = sanitizeFolderName(folderName)
        val cached = cachedFolderId.trim()
        if (cached.isNotEmpty()) {
            val checkReq = driveRequest("$apiBase/drive/v3/files/$cached?fields=id,name,trashed,mimeType", accessToken).build()
            runCatching {
                http.newCall(checkReq).execute().use { resp ->
                    if (resp.isSuccessful) {
                        val obj = json.parseToJsonElement(resp.body?.string().orEmpty()).jsonObject
                        val trashed = obj["trashed"]?.jsonPrimitive?.contentOrNull == "true"
                        val mime = obj["mimeType"]?.jsonPrimitive?.contentOrNull.orEmpty()
                        val name = obj["name"]?.jsonPrimitive?.contentOrNull.orEmpty()
                        val id = obj["id"]?.jsonPrimitive?.contentOrNull.orEmpty()
                        if (!trashed && mime == FOLDER_MIME && name == cleanName && id.isNotEmpty()) {
                            return id
                        }
                    }
                }
            }
        }

        val q = "name='${escapeDriveQuery(cleanName)}' and mimeType='$FOLDER_MIME' and trashed=false"
        val listUrl = "$apiBase/drive/v3/files?q=${urlEncode(q)}&fields=files(id,name,trashed,mimeType)&spaces=drive&pageSize=10"
        val listReq = driveRequest(listUrl, accessToken).build()
        http.newCall(listReq).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (resp.code == 401) error("Google Drive session expired or revoked — click Reconnect.")
            if (!resp.isSuccessful) error(formatDriveApiError(resp.code, raw, "Google Drive folder lookup failed"))
            val files = json.parseToJsonElement(raw).jsonObject["files"]?.jsonArray.orEmpty()
            for (el in files) {
                val obj = el.jsonObject
                val trashed = obj["trashed"]?.jsonPrimitive?.contentOrNull == "true"
                val name = obj["name"]?.jsonPrimitive?.contentOrNull.orEmpty()
                val id = obj["id"]?.jsonPrimitive?.contentOrNull.orEmpty()
                if (!trashed && name == cleanName && id.isNotEmpty()) return id
            }
        }

        val createBody = buildJsonObject {
            put("name", cleanName)
            put("mimeType", FOLDER_MIME)
        }.toString()
        val createReq = driveRequest("$apiBase/drive/v3/files?fields=id,name,trashed,mimeType", accessToken)
            .post(createBody.toRequestBody(jsonType))
            .build()
        return http.newCall(createReq).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) error(formatDriveApiError(resp.code, raw, "Google Drive folder creation failed"))
            json.parseToJsonElement(raw).jsonObject["id"]?.jsonPrimitive?.contentOrNull
                ?: error("Missing folder id in Drive response")
        }
    }

    fun findSyncFile(
        accessToken: String,
        folderId: String,
        apiBase: String = DRIVE_API_BASE,
    ): String? {
        val q = "'${escapeDriveQuery(folderId)}' in parents and name='${escapeDriveQuery(CloudSyncManager.SYNC_FILENAME)}' and trashed=false"
        val url = "$apiBase/drive/v3/files?q=${urlEncode(q)}&fields=files(id,name)&spaces=drive&orderBy=modifiedTime%20desc&pageSize=5"
        val req = driveRequest(url, accessToken).build()
        return http.newCall(req).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) error(formatDriveApiError(resp.code, raw, "Google Drive file search failed"))
            val root = json.parseToJsonElement(raw).jsonObject
            root["files"]?.jsonArray?.firstOrNull()?.jsonObject?.get("id")?.jsonPrimitive?.contentOrNull
        }
    }

    fun downloadFile(
        accessToken: String,
        fileId: String,
        apiBase: String = DRIVE_API_BASE,
    ): String {
        val req = driveRequest("$apiBase/drive/v3/files/$fileId?alt=media", accessToken).build()
        return http.newCall(req).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) error(formatDriveApiError(resp.code, raw, "Google Drive download rejected"))
            raw
        }
    }

    fun uploadSyncFile(
        accessToken: String,
        folderId: String,
        existingFileId: String?,
        jsonBody: String,
        apiBase: String = DRIVE_API_BASE,
    ): String {
        if (!existingFileId.isNullOrBlank()) {
            val req = driveRequest("$apiBase/upload/drive/v3/files/$existingFileId?uploadType=media&fields=id", accessToken)
                .patch(jsonBody.toRequestBody(jsonType))
                .build()
            return http.newCall(req).execute().use { resp ->
                val raw = resp.body?.string().orEmpty()
                if (!resp.isSuccessful) error(formatDriveApiError(resp.code, raw, "Google Drive update rejected"))
                existingFileId
            }
        }
        val boundary = "musicplayer_sync_${UUID.randomUUID().toString().replace("-", "")}"
        val payload = buildMultipartUpload(boundary, folderId, CloudSyncManager.SYNC_FILENAME, jsonBody)
        val mediaType = "multipart/related; boundary=$boundary".toMediaType()
        val req = driveRequest("$apiBase/upload/drive/v3/files?uploadType=multipart&fields=id", accessToken)
            .post(payload.toRequestBody(mediaType))
            .build()
        return http.newCall(req).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) error(formatDriveApiError(resp.code, raw, "Google Drive file creation rejected"))
            json.parseToJsonElement(raw).jsonObject["id"]?.jsonPrimitive?.contentOrNull
                ?: error("Missing file id in Drive upload response")
        }
    }

    private fun driveRequest(url: String, accessToken: String): Request.Builder =
        Request.Builder()
            .url(url)
            .header("Authorization", "Bearer $accessToken")
            .header("User-Agent", "MusicPlayerAndroid/${BuildConfig.VERSION_NAME}")

    companion object {
        const val DEFAULT_GDRIVE_FOLDER = "MusicPlayer-Sync"
        const val GDRIVE_CONSOLE_URL = "https://console.cloud.google.com/apis/credentials"
        const val GDRIVE_ENABLE_API_URL = "https://console.cloud.google.com/apis/library/drive.googleapis.com"
        const val DRIVE_API_BASE = "https://www.googleapis.com"
        const val APP_RETURN_DEEP_LINK = "musicplayer://gdrive-auth"
        private const val OAUTH_AUTH_URL = "https://accounts.google.com/o/oauth2/v2/auth"
        private const val OAUTH_TOKEN_URL = "https://oauth2.googleapis.com/token"
        private const val DRIVE_SCOPE = "https://www.googleapis.com/auth/drive.file"
        private const val FOLDER_MIME = "application/vnd.google-apps.folder"

        private val errJson = Json { ignoreUnknownKeys = true }
        val appInForeground = MutableStateFlow(true)

        fun setAppForeground(fg: Boolean) {
            appInForeground.value = fg
        }

        fun builtinClientId(): String = BuildConfig.GOOGLE_CLIENT_ID.trim()
        fun builtinClientSecret(): String = BuildConfig.GOOGLE_CLIENT_SECRET.trim()

        fun effectiveClientId(configured: String): String =
            configured.trim().ifEmpty { builtinClientId() }

        fun sanitizeFolderName(raw: String): String {
            val cleaned = raw.trim()
                .filterNot { it.isISOControl() }
                .map { if (it == '/' || it == '\\') '-' else it }
                .joinToString("")
                .trim()
                .trim('.')
            return if (cleaned.isEmpty()) DEFAULT_GDRIVE_FOLDER else cleaned.take(100)
        }

        fun escapeDriveQuery(value: String): String =
            value.replace("\\", "\\\\").replace("'", "\\'")

        fun isSessionExpiredError(msg: String?): Boolean {
            val low = msg.orEmpty().lowercase()
            return "invalid_grant" in low ||
                "revoked" in low ||
                "expired" in low ||
                "reconnect" in low ||
                "http 401" in low
        }

        fun parseOAuthRefreshError(status: Int, rawBody: String): String {
            val oauthErr = runCatching {
                errJson.parseToJsonElement(rawBody).jsonObject["error"]?.jsonPrimitive?.contentOrNull?.trim()?.lowercase().orEmpty()
            }.getOrDefault("")
            return when {
                oauthErr == "invalid_client" -> "Invalid Google OAuth credentials — verify your Client ID/Secret and reconnect."
                oauthErr == "invalid_grant" || status == 401 || status == 400 ->
                    "Google Drive session expired or revoked — click Reconnect to renew access."
                oauthErr.isNotEmpty() -> "Google token refresh failed (HTTP $status: $oauthErr)"
                else -> "Google token refresh failed (HTTP $status)"
            }
        }

        fun formatDriveApiError(status: Int, rawBody: String, fallback: String): String {
            var reason = ""
            var message = ""
            runCatching {
                val err = errJson.parseToJsonElement(rawBody).jsonObject["error"]?.jsonObject ?: return@runCatching
                message = err["message"]?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
                reason = err["errors"]?.jsonArray?.firstOrNull()?.jsonObject?.get("reason")?.jsonPrimitive?.contentOrNull?.trim().orEmpty()
                if (reason.isEmpty()) {
                    reason = err["details"]?.jsonArray
                        ?.firstNotNullOfOrNull { it.jsonObject["reason"]?.jsonPrimitive?.contentOrNull?.trim()?.takeIf(String::isNotEmpty) }
                        .orEmpty()
                }
            }
            val lowReason = reason.lowercase()
            val lowMsg = message.lowercase()
            if ("accessnotconfigured" in lowReason || "service_disabled" in lowReason || "has not been used in project" in lowMsg || "is disabled" in lowMsg) {
                return "Google Drive API is disabled on your Google Cloud project — click 'Enable Drive API' and try again."
            }
            if ("insufficientpermissions" in lowReason || "insufficient" in lowReason || "insufficient authentication scopes" in lowMsg || "insufficient permission" in lowMsg) {
                return "Google Drive permission was not granted during sign-in — disconnect, reconnect, and allow Google Drive access."
            }
            if (status == 401) {
                return "Google Drive session expired or revoked — click Reconnect."
            }
            if (message.isNotEmpty()) {
                return "$fallback (HTTP $status): ${message.take(180)}"
            }
            return "$fallback (HTTP $status)"
        }

        fun buildReturnToAppHtml(errorMessage: String?): String {
            if (errorMessage == null) {
                return "<!doctype html><html lang='en'><meta charset='utf-8'>" +
                    "<meta http-equiv='refresh' content='0;url=$APP_RETURN_DEEP_LINK'>" +
                    "<title>Returning to Music Player…</title>" +
                    "<style>body{font:16px system-ui;background:#0b0b0f;color:#f3f4f7;max-width:34rem;margin:12vh auto;padding:2rem;text-align:center}" +
                    "h1{color:#34d399}a{display:inline-block;margin-top:1rem;padding:12px 24px;border-radius:10px;background:#8b5cf6;color:#fff;text-decoration:none;font-weight:600}</style>" +
                    "<h1>Google authorization received</h1>" +
                    "<p>Returning to Music Player to finish Google Drive connection…</p>" +
                    "<a href='$APP_RETURN_DEEP_LINK'>Return to Music Player</a>" +
                    "<script>try{window.location.replace('$APP_RETURN_DEEP_LINK');}catch(e){}</script></html>"
            }
            val safe = errorMessage.replace("<", "&lt;").replace(">", "&gt;")
            return "<!doctype html><html lang='en'><meta charset='utf-8'><title>Sign-in failed</title>" +
                "<style>body{font:16px system-ui;background:#0b0b0f;color:#f3f4f7;max-width:34rem;margin:12vh auto;padding:2rem}h1{color:#f87171}</style>" +
                "<h1>Sign-in failed</h1><p>$safe</p></html>"
        }

        fun generatePkcePair(): Pair<String, String> {
            val verifier = UUID.randomUUID().toString().replace("-", "") +
                UUID.randomUUID().toString().replace("-", "")
            val digest = MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray(Charsets.US_ASCII))
            val challenge = Base64.encodeToString(digest, Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING)
            return verifier to challenge
        }

        fun buildAuthUrl(clientId: String, redirectUri: String, state: String, codeChallenge: String): String =
            "$OAUTH_AUTH_URL?client_id=${urlEncode(clientId)}&redirect_uri=${urlEncode(redirectUri)}" +
                "&response_type=code&scope=${urlEncode(DRIVE_SCOPE)}&access_type=offline&prompt=consent" +
                "&state=${urlEncode(state)}&code_challenge=${urlEncode(codeChallenge)}&code_challenge_method=S256"

        fun parseOAuthCallback(requestLine: String): Triple<String?, String?, String?>? {
            val parts = requestLine.split(' ')
            if (parts.size < 2) return null
            val target = parts[1]
            val qIdx = target.indexOf('?')
            if (qIdx < 0) return null
            val path = target.substring(0, qIdx)
            if (!path.startsWith("/callback")) return null
            var code: String? = null
            var state: String? = null
            var error: String? = null
            for (pair in target.substring(qIdx + 1).split('&')) {
                val eq = pair.indexOf('=')
                val k = if (eq >= 0) pair.substring(0, eq) else pair
                val v = if (eq >= 0) urlDecode(pair.substring(eq + 1)) else ""
                when (k) {
                    "code" -> code = v
                    "state" -> state = v
                    "error" -> error = v
                }
            }
            return Triple(code, state, error)
        }

        fun buildMultipartUpload(boundary: String, folderId: String, fileName: String, jsonBody: String): ByteArray {
            val meta = buildJsonObject {
                put("name", fileName)
                putJsonArray("parents") { add(kotlinx.serialization.json.JsonPrimitive(folderId)) }
                put("mimeType", "application/json")
            }.toString()
            return buildString {
                append("--").append(boundary).append("\r\n")
                append("Content-Type: application/json; charset=UTF-8\r\n\r\n")
                append(meta).append("\r\n")
                append("--").append(boundary).append("\r\n")
                append("Content-Type: application/json; charset=UTF-8\r\n\r\n")
                append(jsonBody).append("\r\n")
                append("--").append(boundary).append("--\r\n")
            }.toByteArray(Charsets.UTF_8)
        }

        private fun urlEncode(v: String): String = URLEncoder.encode(v, "UTF-8").replace("+", "%20")
        private fun urlDecode(v: String): String = URLDecoder.decode(v, "UTF-8")
    }
}
