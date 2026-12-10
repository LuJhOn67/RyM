package com.rymplayer.ui

import com.rymplayer.tr
import android.annotation.SuppressLint
import android.webkit.CookieManager
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import com.rymplayer.AppViewModel
import com.rymplayer.data.MusicApi

private const val SIGN_IN = "https://accounts.google.com/ServiceLogin?service=youtube&passive=true&continue=https%3A%2F%2Fmusic.youtube.com%2F"

@Composable
fun LoginScreen(vm: AppViewModel) {
    // The page the sign-in opens on: null until an account is picked.
    var web by remember { mutableStateOf<String?>(null) }
    val activity = androidx.compose.ui.platform.LocalContext.current as? android.app.Activity
    // The Google accounts already on the phone: pick one instead of typing it in again.
    val pick = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult()) { r ->
        val name = r.data?.getStringExtra(android.accounts.AccountManager.KEY_ACCOUNT_NAME)
        if (r.resultCode != android.app.Activity.RESULT_OK) return@rememberLauncherForActivityResult
        if (name == null || activity == null) {
            web = SIGN_IN
            return@rememberLauncherForActivityResult
        }
        web = signInFor(activity, name) { web = it }
    }
    web?.let { url ->
        SignInWeb(url) { cookie -> vm.start(cookie) }
        return
    }
    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color(0xFF3A0B1A), Color.Black))), contentAlignment = Alignment.Center) {
        Column(Modifier.fillMaxWidth().padding(32.dp).appear("login"), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
            Box(Modifier.size(84.dp).clip(CircleShape).background(Accent), contentAlignment = Alignment.Center) {
                Icon(Icons.Default.PlayArrow, null, tint = Color.White, modifier = Modifier.size(48.dp))
            }
            Spacer(Modifier.height(18.dp))
            // White on its own dark background, whatever the theme (a light one made it dark).
            Text("RyM", fontSize = 36.sp, fontWeight = FontWeight.Bold, color = Color.White)
            Text(tr("YouTube Music, your way"), color = Dim)
            Spacer(Modifier.height(36.dp))
            Button({
                runCatching { pick.launch(android.accounts.AccountManager.newChooseAccountIntent(null, null, arrayOf("com.google"), null, null, null, null)) }
                    .onFailure { web = SIGN_IN }
            }, Modifier.fillMaxWidth().height(52.dp)) { Text(tr("Sign in with Google"), fontSize = 16.sp) }
            TextButton(vm::guest, Modifier.padding(top = 8.dp)) { Text(tr("Continue without an account"), color = Color.White) }
            if (vm.status.isNotEmpty()) Text(vm.status, color = Dim, fontSize = 13.sp, modifier = Modifier.padding(top = 12.dp))
        }
    }
}

/**
 * Signing in as `name`, an account on the phone. First Android itself is asked for a sign-in link
 * for YouTube (no password: the phone already has the account; Android may ask "allow RyM?"),
 * given to [then] when it comes. Until then, and when Android says no, it's Google's sign-in page
 * with the account already filled in, which can offer "tap Yes on your phone".
 */
private fun signInFor(activity: android.app.Activity, name: String, then: (String) -> Unit): String {
    val page = SIGN_IN + "&Email=" + java.net.URLEncoder.encode(name, "UTF-8")
    runCatching {
        android.accounts.AccountManager.get(activity).getAuthToken(
            android.accounts.Account(name, "com.google"),
            "weblogin:service=youtube&continue=" + java.net.URLEncoder.encode(MusicApi.ORIGIN + "/", "UTF-8"),
            null, activity,
            { f -> runCatching { f.result.getString(android.accounts.AccountManager.KEY_AUTHTOKEN) }.getOrNull()?.takeIf { it.startsWith("https://") }?.let(then) },
            null,
        )
    }
    return page
}

/** Google's sign-in page at [url]; done once YouTube Music has the session cookies. */
@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun SignInWeb(url: String, onDone: (String) -> Unit) {
    AndroidView(
        modifier = Modifier.fillMaxSize().statusBarsPadding(),
        factory = { context ->
            CookieManager.getInstance().setAcceptCookie(true)
            WebView(context).apply {
                settings.javaScriptEnabled = true
                settings.domStorageEnabled = true
                CookieManager.getInstance().setAcceptThirdPartyCookies(this, true)
                webViewClient = object : WebViewClient() {
                    override fun onPageFinished(view: WebView, url: String) {
                        if (!url.startsWith(MusicApi.ORIGIN)) return
                        val cookie = CookieManager.getInstance().getCookie(MusicApi.ORIGIN) ?: return
                        // Android's link signs in without the page that sets LOGIN_INFO.
                        if ("SAPISID=" in cookie && ("LOGIN_INFO=" in cookie || !(view.tag as String).startsWith(SIGN_IN))) onDone(cookie)
                    }
                }
                tag = url
                loadUrl(url)
            }
        },
        // The link from Android arrives after the page opened: go there.
        update = { if (it.tag != url) { it.tag = url; it.loadUrl(url) } },
    )
}
