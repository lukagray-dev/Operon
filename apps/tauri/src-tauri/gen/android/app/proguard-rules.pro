# Add project specific ProGuard rules here.
# You can control the set of applied configuration files using the
# proguardFiles setting in build.gradle.
#
# For more details, see
#   http://developer.android.com/guide/developing/tools/proguard.html

# If your project uses WebView with JS, uncomment the following
# and specify the fully qualified class name to the JavaScript interface
# class:
#-keepclassmembers class fqcn.of.javascript.interface.for.webview {
#   public *;
#}

# Uncomment this to preserve the line number information for
# debugging stack traces.
#-keepattributes SourceFile,LineNumberTable

# If you keep the line number information, uncomment this to
# hide the original source file name.
#-renamesourcefileattribute SourceFile

# Keep JNI-invoked OAuth / Android Keystore bridge methods in release builds.
-keepclassmembers class dev.operon.client.MainActivity {
    public void openExternalUrl(java.lang.String);
    public java.lang.String keystoreEncrypt(java.lang.String);
    public java.lang.String keystoreDecrypt(java.lang.String);
}

-keep class dev.operon.client.OperonAuthBridge {
    public static void openExternalUrl(android.content.Context, java.lang.String);
    public static java.lang.String keystoreEncrypt(java.lang.String);
    public static java.lang.String keystoreDecrypt(java.lang.String);
}