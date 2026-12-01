package com.ironhorizon.plugin

import android.app.ActivityManager
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.PowerManager
import android.view.WindowInsets
import com.google.android.play.core.assetpacks.AssetPackManagerFactory
import com.google.android.play.core.integrity.IntegrityManagerFactory
import com.google.android.play.core.integrity.IntegrityServiceException
import com.google.android.play.core.integrity.IntegrityTokenRequest
import org.godotengine.godot.Dictionary
import org.godotengine.godot.Godot
import org.godotengine.godot.plugin.GodotPlugin
import org.godotengine.godot.plugin.SignalInfo
import org.godotengine.godot.plugin.UsedByGodot

/**
 * Minimal Godot v2 Android Plugin for IRON HORIZON: TACTICAL COMMAND (v4.2).
 *
 * Exposes:
 *  - getCurrentThermalStatus(): Int (SDK >= 29 PowerManager thermal status; -1 on API 26..28)
 *  - requestPlayIntegrityToken(nonce: String) -> emits integrity_token_ready / integrity_token_failed
 *  - getDeviceTierHints(): Dictionary (RAM MB, CPU cores, Vulkan API version, DisplayCutout safe insets)
 *  - getAssetPackAssetsPath(packName: String): String (PAD install-time/on-demand assets path)
 */
class IronHorizonAndroidPlugin(godot: Godot) : GodotPlugin(godot) {

    override fun getPluginName(): String = "IronHorizonAndroidPlugin"

    override fun getPluginSignals(): MutableSet<SignalInfo> = mutableSetOf(
        SignalInfo("integrity_token_ready", String::class.java),
        SignalInfo("integrity_token_failed", Integer::class.java, String::class.java),
    )

    @UsedByGodot
    fun getCurrentThermalStatus(): Int {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            return -1
        }
        val act = activity ?: return -1
        val pm = act.getSystemService(Context.POWER_SERVICE) as? PowerManager ?: return -1
        return try {
            pm.currentThermalStatus
        } catch (_: Throwable) {
            -1
        }
    }

    @UsedByGodot
    fun requestPlayIntegrityToken(nonce: String) {
        val trimmed = nonce.trim()
        if (trimmed.isEmpty()) {
            emitSignal("integrity_token_failed", Integer.valueOf(-1), "empty_nonce")
            return
        }
        val act = activity
        if (act == null) {
            emitSignal("integrity_token_failed", Integer.valueOf(-2), "no_activity")
            return
        }
        try {
            val integrityManager = IntegrityManagerFactory.create(act.applicationContext)
            val request = IntegrityTokenRequest.builder()
                .setNonce(trimmed)
                .build()
            integrityManager
                .requestIntegrityToken(request)
                .addOnSuccessListener { response ->
                    val token = response.token().orEmpty()
                    if (token.isEmpty()) {
                        emitSignal("integrity_token_failed", Integer.valueOf(-3), "empty_token")
                    } else {
                        emitSignal("integrity_token_ready", token)
                    }
                }
                .addOnFailureListener { exc ->
                    val code = if (exc is IntegrityServiceException) {
                        exc.errorCode
                    } else {
                        -4
                    }
                    val msg = exc.message ?: exc.javaClass.simpleName
                    emitSignal("integrity_token_failed", Integer.valueOf(code), msg)
                }
        } catch (t: Throwable) {
            emitSignal(
                "integrity_token_failed",
                Integer.valueOf(-5),
                t.message ?: t.javaClass.simpleName,
            )
        }
    }

    @UsedByGodot
    fun getDeviceTierHints(): Dictionary {
        val out = Dictionary()
        val act = activity
        val totalRamMb = if (act != null) {
            try {
                val am = act.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
                val memInfo = ActivityManager.MemoryInfo()
                if (am != null) {
                    am.getMemoryInfo(memInfo)
                    (memInfo.totalMem / (1024L * 1024L)).toInt()
                } else {
                    0
                }
            } catch (_: Throwable) {
                0
            }
        } else {
            0
        }

        val cpuCores = Runtime.getRuntime().availableProcessors()
        val vulkanVersion = queryVulkanHardwareVersion(act)
        val insets = querySafeAreaInsets(act)

        out["total_ram_mb"] = totalRamMb
        out["cpu_cores"] = cpuCores
        out["vulkan_api_version"] = vulkanVersion
        out["sdk_int"] = Build.VERSION.SDK_INT
        out["safe_area_left"] = insets[0]
        out["safe_area_top"] = insets[1]
        out["safe_area_right"] = insets[2]
        out["safe_area_bottom"] = insets[3]
        return out
    }

    @UsedByGodot
    fun getSafeAreaInsets(): IntArray = querySafeAreaInsets(activity)

    @UsedByGodot
    fun getAssetPackAssetsPath(packName: String): String {
        val act = activity ?: return ""
        val cleanName = packName.trim()
        if (cleanName.isEmpty()) {
            return ""
        }
        return try {
            val manager = AssetPackManagerFactory.getInstance(act.applicationContext)
            manager.getPackLocation(cleanName)?.assetsPath().orEmpty()
        } catch (_: Throwable) {
            ""
        }
    }

    private fun queryVulkanHardwareVersion(act: android.app.Activity?): Int {
        if (act == null) {
            return 0
        }
        return try {
            val features = act.packageManager.systemAvailableFeatures
            for (feature in features) {
                if (PackageManager.FEATURE_VULKAN_HARDWARE_VERSION == feature.name) {
                    return feature.version
                }
            }
            0
        } catch (_: Throwable) {
            0
        }
    }

    private fun querySafeAreaInsets(act: android.app.Activity?): IntArray {
        val zero = intArrayOf(0, 0, 0, 0)
        if (act == null || Build.VERSION.SDK_INT < Build.VERSION_CODES.P) {
            return zero
        }
        return try {
            val decor = act.window?.decorView ?: return zero
            val rootInsets = decor.rootWindowInsets ?: return zero
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val cut = rootInsets.getInsetsIgnoringVisibility(WindowInsets.Type.displayCutout())
                intArrayOf(cut.left, cut.top, cut.right, cut.bottom)
            } else {
                @Suppress("DEPRECATION")
                val cut = rootInsets.displayCutout
                if (cut != null) {
                    intArrayOf(
                        cut.safeInsetLeft,
                        cut.safeInsetTop,
                        cut.safeInsetRight,
                        cut.safeInsetBottom,
                    )
                } else {
                    zero
                }
            }
        } catch (_: Throwable) {
            zero
        }
    }
}
