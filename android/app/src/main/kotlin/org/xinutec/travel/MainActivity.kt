package org.xinutec.travel

import android.Manifest
import android.content.pm.PackageManager
import android.net.Uri
import android.webkit.GeolocationPermissions
import androidx.activity.result.contract.ActivityResultContracts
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

        // The Nextcloud identity provider the login bounces through.
        const val NC_HOST = "dash.xinutec.org"
    }
}
