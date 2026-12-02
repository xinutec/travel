package org.xinutec.travel

import org.xinutec.shell.ShellConfig
import org.xinutec.shell.WebShellActivity

/**
 * Every reservation in one place — the Angular app served at [TRAVEL_URL], in the fleet's
 * shared [WebShellActivity]. Reachable over the VPN only and behind a Nextcloud
 * sign-in; the WebView keeps the session cookie, so it is a one-time login.
 *
 * Nothing here but the address: everything a wrapper does belongs to
 * `org.xinutec:shell`.
 */
class MainActivity : WebShellActivity() {
    override val shell =
        ShellConfig(
            url = TRAVEL_URL,
            // The app plus the Nextcloud login hop. Without the second, the OAuth
            // round-trip is ejected to the browser and the app can never sign in;
            // everything else opens in the real browser.
            allowedHosts = setOf("travel.xinutec.org", NC_HOST),
        )

    private companion object {
        // The itinerary (HTTPS, VPN-only DNS, behind a login).
        const val TRAVEL_URL = "https://travel.xinutec.org/"

        // The Nextcloud identity provider the login bounces through.
        const val NC_HOST = "dash.xinutec.org"
    }
}
