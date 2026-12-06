package io.bridge.app.service

import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.NetworkCapabilities
import java.io.ByteArrayOutputStream
import java.net.Inet4Address

object NetworkFingerprintHelper {
    fun currentIdentity(cm: ConnectivityManager): ByteArray? {
        val network = cm.activeNetwork ?: return null
        val caps = cm.getNetworkCapabilities(network) ?: return null
        if (!caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)) {
            return null
        }
        val lp = cm.getLinkProperties(network) ?: return null
        return identityFromLinkProperties(lp)
    }

    fun identityFromLinkProperties(lp: LinkProperties): ByteArray? {
        val defaultGw = lp.routes
            .firstOrNull { it.isDefaultRoute && it.gateway is Inet4Address }
            ?.gateway as? Inet4Address
        val linkAddr = lp.linkAddresses
            .firstOrNull { it.address is Inet4Address }
        if (defaultGw == null && linkAddr == null) return null

        val out = ByteArrayOutputStream()
        if (defaultGw != null) {
            out.write(defaultGw.address)
        }
        if (linkAddr != null) {
            val addrBytes = linkAddr.address.address
            val prefix = linkAddr.prefixLength.coerceIn(0, 32)
            val mask = if (prefix == 0) 0 else (-1 shl (32 - prefix))
            val ipInt =
                ((addrBytes[0].toInt() and 0xff) shl 24) or
                    ((addrBytes[1].toInt() and 0xff) shl 16) or
                    ((addrBytes[2].toInt() and 0xff) shl 8) or
                    (addrBytes[3].toInt() and 0xff)
            val net = ipInt and mask
            out.write((net ushr 24) and 0xff)
            out.write((net ushr 16) and 0xff)
            out.write((net ushr 8) and 0xff)
            out.write(net and 0xff)
            out.write(prefix)
        }
        return out.toByteArray()
    }
}
