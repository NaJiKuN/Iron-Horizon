plugins {
    id("com.android.library") version "8.9.1" apply false
    id("org.jetbrains.kotlin.android") version "2.1.20" apply false
}

tasks.register("assembleDebug") {
    dependsOn(":android_plugin_kotlin:copyDebugAarToGodot")
}

tasks.register("assembleRelease") {
    dependsOn(":android_plugin_kotlin:copyReleaseAarToGodot")
}
