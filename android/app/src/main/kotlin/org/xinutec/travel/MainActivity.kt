package org.xinutec.travel

import android.Manifest
import android.content.pm.PackageManager
import android.net.Uri
import android.view.WindowManager
import android.webkit.GeolocationPermissions
import android.webkit.WebView
import androidx.activity.result.contract.ActivityResultContracts
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONObject
import org.xinutec.shell.ShellConfig
import org.xinutec.shell.WebShellActivity

/**
 * Every reservation in one place — the Angular app served at [TRAVEL_URL], in the
 * fleet's shared [WebShellActivity]. Reachable over the VPN only and behind a
 * Nextcloud sign-in; the WebView keeps the session cookie, so it is a one-time login.
 *
 * Adds one thing the shell does not: the page's location, so the Next card can
 * tell when you are already at the station. It goes to travel's own page only,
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

    override fun createWebChromeClient() = TravelWebChromeClient()

    /**
     * `TravelBridge`, for travel's own page and its main frame only (checked by
     * the origin rule and again here): `{op:"brightness", on}` turns the screen
     * to full while a ticket shows, and back to the system's level after.
     */
    override fun onWebViewCreated(web: WebView) {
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
