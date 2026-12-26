package com.rclash.remote

import android.annotation.TargetApi
import android.net.DnsResolver
import android.os.Build
import android.os.CancellationSignal
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.dnsoverhttps.DnsOverHttps
import java.net.InetAddress
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit

// Called only from a Rust blocking worker. No subscription URL or headers cross JNI.
internal object SubscriptionDns {
    private val aliDns by lazy {
        val client = OkHttpClient.Builder()
            .callTimeout(5, TimeUnit.SECONDS)
            .followRedirects(false)
            .build()
        DnsOverHttps.Builder()
            .client(client)
            .url("https://dns.alidns.com/dns-query".toHttpUrl())
            .bootstrapDnsHosts(InetAddress.getByName("223.5.5.5"), InetAddress.getByName("223.6.6.6"))
            .post(true)
            .build()
    }

    fun resolve(host: String, encrypted: Boolean): String {
        val addresses = when {
            encrypted -> aliDns.lookup(host)
            Build.VERSION.SDK_INT >= 29 -> freshLookup(host)
            else -> InetAddress.getAllByName(host).toList()
        }
        return addresses.mapNotNull { it.hostAddress }.joinToString("\n")
    }

    @TargetApi(29)
    private fun freshLookup(host: String): List<InetAddress> {
        val signal = CancellationSignal()
        val result = CompletableFuture<List<InetAddress>>()
        try {
            DnsResolver.getInstance().query(null, host, DnsResolver.FLAG_NO_CACHE_LOOKUP,
                { it.run() }, signal, object : DnsResolver.Callback<List<InetAddress>> {
                    override fun onAnswer(answer: List<InetAddress>, rcode: Int) {
                        result.complete(if (rcode == 0) answer else emptyList())
                    }
                    override fun onError(error: DnsResolver.DnsException) {
                        result.complete(emptyList())
                    }
                })
            return result.get(3, TimeUnit.SECONDS)
        } finally {
            signal.cancel()
        }
    }
}
