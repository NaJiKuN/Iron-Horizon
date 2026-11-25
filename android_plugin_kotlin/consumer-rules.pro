# Keep Godot v2 Android Plugin entrypoints and @UsedByGodot methods intact under R8/ProGuard.
-keep class com.ironhorizon.tacticalcommand.plugin.IronHorizonAndroidPlugin { *; }
-keepclassmembers class * {
    @org.godotengine.godot.plugin.UsedByGodot *;
}
