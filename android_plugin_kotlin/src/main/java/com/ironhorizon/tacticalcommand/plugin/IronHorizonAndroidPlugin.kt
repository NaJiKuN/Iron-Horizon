package com.ironhorizon.tacticalcommand.plugin

import android.app.ActivityManager
import android.content.Context
import android.content.pm.FeatureInfo
import android.content.pm.PackageManager
import android.os.Build
import android.os.PowerManager
import android.view.WindowInsets
import com.google.android.play.core.integrity.IntegrityManagerFactory
import com.google.android.play.core.integrity.IntegrityTokenRequest
import com.google.android.play.core.integrity.StandardIntegrityException
import com.google.android.play.core.integrity.StandardIntegrityManager
import com.google.android.play.core.integrity.IntegrityServiceException
import org.godotengine.godot.Dictionary
import org.godotengine.godot.Godot
import org.godotengine.godot.plugin.GodotPlugin
import org.godotengine.godot.plugin.SignalInfo
import org.godotengine.godot.plugin.UsedByGodot
import java.util.concurrent.atomic.AtomicReference

/**
 * Official Godot 4.4.1 v2 Kotlin Android Plugin for IRON HORIZON: TACTICAL COMMAND.
 *
 * Exposes singleton "IronHorizonAndroidPlugin" with:
 * - getCurrentThermalStatus(): Int (SDK_INT >= 29 PowerManager guard; returns -1 on API 26-28)
 * - setCloudProjectNumber(projectNumber: Long) / prepareStandardIntegrityProvider()
 * - requestPlayIntegrityToken(nonce: String) -> emits integrity_token_ready / integrity_token_failed
 * - getDeviceTierHints(): Dictionary (RAM MB, CPU cores, Vulkan version, SafeArea/DisplayCutout insets)
 */
class IronHorizonAndroidPlugin(godot: Godot) : GodotPlugin(godot) {

    companion object {
        const val PLUGIN_NAME = "IronHorizonAndroidPlugin"
        const val SIGNAL_INTEGRITY_TOKEN_READY = "integrity_token_ready"
        const val SIGNAL_INTEGRITY_TOKEN_FAILED = "integrity_token_failed"

        private const val ERR_NO_ACTIVITY = -1001
        private const val ERR_INVALID_NONCE = -1002
        private const val ERR_UNKNOWN = -1099
        private const val HIGH_TIER_RAM_THRESHOLD_MB = 7168L
    }

    @Volatile
    private var cloudProjectNumber: Long = 0L

    private val standardTokenProviderRef =
        AtomicReference<StandardIntegrityManager.StandardIntegrityTokenProvider?>(null)

    override fun getPluginName(): String = PLUGIN_NAME

    override fun getPluginSignals(): MutableSet<SignalInfo> {
        return mutableSetOf(
            SignalInfo(SIGNAL_INTEGRITY_TOKEN_READY, String::class.java),
            SignalInfo(SIGNAL_INTEGRITY_TOKEN_FAILED, Integer::class.java, String::class.java)
        )
    }

    /**
     * Returns Android PowerManager.currentThermalStatus on API 29+ (Android 10+).
     * Safely returns -1 on API 26-28 (or if PowerManager is unavailable) so
     * PlatformServices seamlessly activates the p95 frame-time governor.
     */
    @UsedByGodot
    fun getCurrentThermalStatus(): Int {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            return -1
        }
        val ctx = activity?.applicationContext ?: return -1
        val powerManager = ctx.getSystemService(Context.POWER_SERVICE) as? PowerManager ?: return -1
        return powerManager.currentThermalStatus
    }

    /**
     * Optional configuration for Google Play Standard Integrity API warm-up.
     * Cloud project number is passed at runtime from server/lobby config (never hardcoded in git).
     */
    @UsedByGodot
    fun setCloudProjectNumber(projectNumber: Long) {
        if (projectNumber > 0L) {
            cloudProjectNumber = projectNumber
        }
    }

    /**
     * Warms up the Play Integrity StandardIntegrityTokenProvider asynchronously when a
     * Google Cloud project number is configured.
     */
    @UsedByGodot
    fun prepareStandardIntegrityProvider() {
        val projectNum = cloudProjectNumber
        val ctx = activity?.applicationContext ?: return
        if (projectNum <= 0L) {
            return
        }
        val standardManager = IntegrityManagerFactory.createStandard(ctx)
        val prepareReq = StandardIntegrityManager.PrepareIntegrityTokenRequest.builder()
            .setCloudProjectNumber(projectNum)
            .build()
        standardManager.prepareIntegrityToken(prepareReq)
            .addOnSuccessListener { provider ->
                standardTokenProviderRef.set(provider)
            }
            .addOnFailureListener {
                // Provider warm-up failure falls back cleanly when requestPlayIntegrityToken runs.
                standardTokenProviderRef.set(null)
            }
    }

    /**
     * Requests a Google Play Integrity token asynchronously for the server-issued nonce.
     * Uses prepared StandardIntegrityTokenProvider when available, otherwise classic IntegrityManager.
     * Emits:
     *   - integrity_token_ready(token: String)
     *   - integrity_token_failed(code: Int, message: String)
     */
    @UsedByGodot
    fun requestPlayIntegrityToken(nonce: String) {
        val trimmedNonce = nonce.trim()
        if (trimmedNonce.length < 16) {
            emitSignal(
                SIGNAL_INTEGRITY_TOKEN_FAILED,
                ERR_INVALID_NONCE,
                "Play Integrity nonce must be at least 16 characters."
            )
            return
        }

        val ctx = activity?.applicationContext
        if (ctx == null) {
            emitSignal(
                SIGNAL_INTEGRITY_TOKEN_FAILED,
                ERR_NO_ACTIVITY,
                "Android Activity context unavailable."
            )
            return
        }

        val provider = standardTokenProviderRef.get()
        if (provider != null) {
            val stdReq = StandardIntegrityManager.StandardIntegrityTokenRequest.builder()
                .setRequestHash(trimmedNonce)
                .build()
            provider.request(stdReq)
                .addOnSuccessListener { response ->
                    emitSignal(SIGNAL_INTEGRITY_TOKEN_READY, response.token())
                }
                .addOnFailureListener { err ->
                    val code = if (err is StandardIntegrityException) err.errorCode else ERR_UNKNOWN
                    emitSignal(
                        SIGNAL_INTEGRITY_TOKEN_FAILED,
                        code,
                        err.message ?: "Standard Play Integrity request failed."
                    )
                }
            return
        }

        val integrityManager = IntegrityManagerFactory.create(ctx)
        val builder = IntegrityTokenRequest.builder().setNonce(trimmedNonce)
        if (cloudProjectNumber > 0L) {
            builder.setCloudProjectNumber(cloudProjectNumber)
        }
        integrityManager.requestIntegrityToken(builder.build())
            .addOnSuccessListener { response ->
                emitSignal(SIGNAL_INTEGRITY_TOKEN_READY, response.token())
            }
            .addOnFailureListener { err ->
                val code = if (err is IntegrityServiceException) err.errorCode else ERR_UNKNOWN
                emitSignal(
                    SIGNAL_INTEGRITY_TOKEN_FAILED,
                    code,
                    err.message ?: "Play Integrity request failed."
                )
            }
    }

    /**
     * Reports hardware capability and DisplayCutout / SafeArea hints for tier selection & HUD framing.
     */
    @UsedByGodot
    fun getDeviceTierHints(): Dictionary {
        val result = Dictionary()
        val act = activity
        val ctx = act?.applicationContext

        var totalRamMb = 4096L
        var availRamMb = 2048L
        if (ctx != null) {
            val am = ctx.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
            if (am != null) {
                val memInfo = ActivityManager.MemoryInfo()
                am.getMemoryInfo(memInfo)
                totalRamMb = memInfo.totalMem / (1024L * 1024L)
                availRamMb = memInfo.availMem / (1024L * 1024L)
            }
        }

        val cpuCores = Runtime.getRuntime().availableProcessors()
        val vulkanVersionRaw = queryVulkanHardwareVersion(ctx)
        val vulkanMajor = (vulkanVersionRaw ushr 22) and 0x3FF
        val vulkanMinor = (vulkanVersionRaw ushr 12) and 0x3FF

        var insetLeft = 0
        var insetTop = 0
        var insetRight = 0
        var insetBottom = 0

        if (act != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val rootInsets: WindowInsets? = act.window?.decorView?.rootWindowInsets
            val cutout = rootInsets?.displayCutout
            if (cutout != null) {
                insetLeft = cutout.safeInsetLeft
                insetTop = cutout.safeInsetTop
                insetRight = cutout.safeInsetRight
                insetBottom = cutout.safeInsetBottom
            }
        }

        result["total_ram_mb"] = totalRamMb.toInt()
        result["available_ram_mb"] = availRamMb.toInt()
        result["cpu_cores"] = cpuCores
        result["vulkan_api_version"] = vulkanVersionRaw
        result["vulkan_major"] = vulkanMajor
        result["vulkan_minor"] = vulkanMinor
        result["sdk_int"] = Build.VERSION.SDK_INT
        result["supports_thermal_api"] = (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q)
        result["safe_inset_left"] = insetLeft
        result["safe_inset_top"] = insetTop
        result["safe_inset_right"] = insetRight
        result["safe_inset_bottom"] = insetBottom
        result["recommended_tier"] = if (totalRamMb >= HIGH_TIER_RAM_THRESHOLD_MB) "high" else "mid"
        return result
    }

    private fun queryVulkanHardwareVersion(ctx: Context?): Int {
        if (ctx == null) {
            return 0
        }
        val pm = ctx.packageManager
        val features: Array<FeatureInfo> = pm.systemAvailableFeatures ?: return 0
        for (feat in features) {
            if (PackageManager.FEATURE_VULKAN_HARDWARE_VERSION == feat.name) {
                return feat.version
            }
        }
        return 0
    }
}
