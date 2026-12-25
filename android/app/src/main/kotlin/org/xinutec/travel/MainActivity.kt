package org.xinutec.travel

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.ContentUris
import android.content.ContentValues
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.MediaStore
import android.view.WindowManager
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.WebView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.RequiresApi
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONObject
import org.xinutec.shell.ShellConfig
import org.xinutec.shell.WebShellActivity
import java.net.HttpURLConnection
import java.net.URL

/**
 * Every reservation in one place — the Angular app served at [TRAVEL_URL], in the
 * fleet's shared [WebShellActivity]. Reachable over the VPN only and behind a
 * Nextcloud sign-in; the WebView keeps the session cookie, so it is a one-time login.
 *
 * Adds one thing the shell does not: the page's location, so it can tell when
 * you are already at the station. It goes to travel's own page only,
 * stays on the phone (the page compares it with the station; nothing is sent),
 * and refusing it leaves the app working as before.
 *
 * And one bridge, `TravelBridge`: full brightness while a ticket's barcode is
 * on screen, so a gate's scanner reads it.
 */
class MainActivity : WebShellActivity() {
    override val shell =
        ShellConfig(
            url = TRAVEL_URL,
            // The app plus the Nextcloud login hop. Without the second, the OAuth
            // round-trip is ejected to the browser and the app can never sign in;
            // everything else opens in the real browser.
            allowedHosts = setOf(TRAVEL_HOST, NC_HOST),
        )

    // The page's location request, held while Android asks the person.
    private var pendingLocation: Pair<String, GeolocationPermissions.Callback>? = null

    private val askLocation =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { granted ->
            val (origin, callback) = pendingLocation ?: return@registerForActivityResult
            pendingLocation = null
            callback.invoke(origin, granted.values.any { it }, false)
        }

    /** The page's paper from the start, light or dark as the phone is; the shell's
     *  black would flash before a light page. */
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val paper = getColor(R.color.paper)
        web.setBackgroundColor(paper)
        root.setBackgroundColor(paper)
    }

    override fun createWebChromeClient() = TravelWebChromeClient()

    /**
     * `TravelBridge`, for travel's own page and its main frame only (checked by
     * the origin rule and again here): `{op:"brightness", on}` turns the screen
     * to full while a ticket shows, and back to the system's level after.
     */
    override fun onWebViewCreated(web: WebView) {
        // A ticket PDF: the WebView cannot show one, so it arrives here as a
        // download. Only travel's own, fetched with the page's session.
        web.setDownloadListener { url, _, disposition, mime, _ ->
            if (Uri.parse(url).host == TRAVEL_HOST &&
                mime == "application/pdf"
            ) {
                openPdf(url, disposition)
            }
        }
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) return
        WebViewCompat.addWebMessageListener(
            web,
            "TravelBridge",
            setOf(TRAVEL_ORIGIN),
        ) { _, message, origin, isMainFrame, _ ->
            if (!isMainFrame || origin.toString().trimEnd('/') != TRAVEL_ORIGIN) {
                return@addWebMessageListener
            }
            val body = message.data?.let { runCatching { JSONObject(it) }.getOrNull() }
            if (body?.optString("op") == "brightness") brightness(body.optBoolean("on"))
        }
    }

    /**
     * Saves a ticket PDF, fetched with the page's cookie, to the phone's
     * Downloads and opens it in the phone's PDF viewer. With no network, the copy
     * saved before opens instead: a ticket opened once is there at the gate.
     * Downloads through MediaStore needs no permission from Android 10 on.
     */
    private fun openPdf(url: String, disposition: String?) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return
        val name =
            disposition
                ?.substringAfter("filename=\"", "")
                ?.substringBefore('"')
                ?.replace(Regex("[^A-Za-z0-9._-]"), "_")
                ?.takeIf { it.endsWith(".pdf") }
                ?: "ticket.pdf"
        val cookie = CookieManager.getInstance().getCookie(url)
        Thread {
            val saved = runCatching { download(url, cookie, name) }.getOrNull() ?: savedPdf(name)
            runOnUiThread { saved?.let(::viewPdf) }
        }.start()
    }

    @RequiresApi(Build.VERSION_CODES.Q)
    private fun download(url: String, cookie: String?, name: String): Uri {
        val conn = URL(url).openConnection() as HttpURLConnection
        conn.connectTimeout = 15_000
        conn.readTimeout = 30_000
        cookie?.let { conn.setRequestProperty("Cookie", it) }
        try {
            check(conn.responseCode == 200) { "HTTP ${conn.responseCode}" }
            // One copy per ticket: a newer one replaces the older.
            savedPdf(name)?.let { contentResolver.delete(it, null, null) }
            val values =
                ContentValues().apply {
                    put(MediaStore.Downloads.DISPLAY_NAME, name)
                    put(MediaStore.Downloads.MIME_TYPE, "application/pdf")
                    put(MediaStore.Downloads.IS_PENDING, 1)
                }
            val uri =
                checkNotNull(
                    contentResolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values),
                )
            checkNotNull(contentResolver.openOutputStream(uri)).use { out ->
                conn.inputStream.use { it.copyTo(out) }
            }
            contentResolver.update(
                uri,
                ContentValues().apply {
                    put(MediaStore.Downloads.IS_PENDING, 0)
                },
                null,
                null,
            )
            return uri
        } finally {
            conn.disconnect()
        }
    }

    /** The copy of `name` this app saved to Downloads before, if any. */
    @RequiresApi(Build.VERSION_CODES.Q)
    private fun savedPdf(name: String): Uri? =
        contentResolver
            .query(
                MediaStore.Downloads.EXTERNAL_CONTENT_URI,
                arrayOf(MediaStore.Downloads._ID),
                "${MediaStore.Downloads.DISPLAY_NAME} = ?",
                arrayOf(name),
                null,
            )?.use { c ->
                if (c.moveToFirst()) {
                    ContentUris.withAppendedId(
                        MediaStore.Downloads.EXTERNAL_CONTENT_URI,
                        c.getLong(0),
                    )
                } else {
                    null
                }
            }

    private fun viewPdf(uri: Uri) {
        val view =
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, "application/pdf")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        try {
            startActivity(view)
        } catch (_: ActivityNotFoundException) {
            // No PDF viewer on the phone: the copy stays in Downloads.
        }
    }

    private fun brightness(on: Boolean) {
        window.attributes =
            window.attributes.apply {
                screenBrightness =
                    if (on) {
                        WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_FULL
                    } else {
                        WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
                    }
            }
    }

    inner class TravelWebChromeClient : ShellWebChromeClient() {
        override fun onGeolocationPermissionsShowPrompt(
            origin: String,
            callback: GeolocationPermissions.Callback,
        ) {
            if (Uri.parse(origin).host != TRAVEL_HOST) {
                callback.invoke(origin, false, false)
                return
            }
            if (hasLocationPermission()) {
                callback.invoke(origin, true, false)
            } else {
                pendingLocation = origin to callback
                askLocation.launch(
                    arrayOf(
                        Manifest.permission.ACCESS_FINE_LOCATION,
                        Manifest.permission.ACCESS_COARSE_LOCATION,
                    ),
                )
            }
        }
    }

    private fun hasLocationPermission() =
        listOf(
            Manifest.permission.ACCESS_FINE_LOCATION,
            Manifest.permission.ACCESS_COARSE_LOCATION,
        ).any {
            checkSelfPermission(it) == PackageManager.PERMISSION_GRANTED
        }

    private companion object {
        const val TRAVEL_HOST = "travel.xinutec.org"

        // The itinerary (HTTPS, VPN-only DNS, behind a login).
        const val TRAVEL_URL = "https://$TRAVEL_HOST/"

        // The same, as the origin a web-message rule takes: no trailing slash.
        const val TRAVEL_ORIGIN = "https://$TRAVEL_HOST"

        // The Nextcloud identity provider the login bounces through.
        const val NC_HOST = "dash.xinutec.org"
    }
}
