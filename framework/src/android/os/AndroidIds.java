package android.os;

import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Android's fixed user and group ids by name, as bionic's {@code getpwnam} and
 * {@code getgrnam} know them ({@code Process.getUidForName}); the host's database has others.
 * Names and numbers from AOSP system/core/libcutils/include/private/android_filesystem_config.h
 * and the app names of bionic libc/bionic/grp_pwd.cpp @ android-15.0.0_r36.
 */
final class AndroidIds {
    private AndroidIds() {}

    private static final Map<String, Integer> IDS = Map.ofEntries(
            Map.entry("root", 0),
            Map.entry("daemon", 1),
            Map.entry("bin", 2),
            Map.entry("sys", 3),
            Map.entry("system", 1000),
            Map.entry("radio", 1001),
            Map.entry("bluetooth", 1002),
            Map.entry("graphics", 1003),
            Map.entry("input", 1004),
            Map.entry("audio", 1005),
            Map.entry("camera", 1006),
            Map.entry("log", 1007),
            Map.entry("compass", 1008),
            Map.entry("mount", 1009),
            Map.entry("wifi", 1010),
            Map.entry("adb", 1011),
            Map.entry("install", 1012),
            Map.entry("media", 1013),
            Map.entry("dhcp", 1014),
            Map.entry("sdcard_rw", 1015),
            Map.entry("vpn", 1016),
            Map.entry("keystore", 1017),
            Map.entry("usb", 1018),
            Map.entry("drm", 1019),
            Map.entry("mdnsr", 1020),
            Map.entry("gps", 1021),
            Map.entry("media_rw", 1023),
            Map.entry("mtp", 1024),
            Map.entry("drmrpc", 1026),
            Map.entry("nfc", 1027),
            Map.entry("sdcard_r", 1028),
            Map.entry("clat", 1029),
            Map.entry("loop_radio", 1030),
            Map.entry("media_drm", 1031),
            Map.entry("package_info", 1032),
            Map.entry("sdcard_pics", 1033),
            Map.entry("sdcard_av", 1034),
            Map.entry("sdcard_all", 1035),
            Map.entry("logd", 1036),
            Map.entry("shared_relro", 1037),
            Map.entry("dbus", 1038),
            Map.entry("tlsdate", 1039),
            Map.entry("media_ex", 1040),
            Map.entry("audioserver", 1041),
            Map.entry("metrics_coll", 1042),
            Map.entry("metricsd", 1043),
            Map.entry("webserv", 1044),
            Map.entry("debuggerd", 1045),
            Map.entry("media_codec", 1046),
            Map.entry("cameraserver", 1047),
            Map.entry("firewall", 1048),
            Map.entry("trunks", 1049),
            Map.entry("nvram", 1050),
            Map.entry("dns", 1051),
            Map.entry("dns_tether", 1052),
            Map.entry("webview_zygote", 1053),
            Map.entry("vehicle_network", 1054),
            Map.entry("media_audio", 1055),
            Map.entry("media_video", 1056),
            Map.entry("media_image", 1057),
            Map.entry("tombstoned", 1058),
            Map.entry("media_obb", 1059),
            Map.entry("ese", 1060),
            Map.entry("ota_update", 1061),
            Map.entry("automotive_evs", 1062),
            Map.entry("lowpan", 1063),
            Map.entry("hsm", 1064),
            Map.entry("reserved_disk", 1065),
            Map.entry("statsd", 1066),
            Map.entry("incidentd", 1067),
            Map.entry("secure_element", 1068),
            Map.entry("lmkd", 1069),
            Map.entry("llkd", 1070),
            Map.entry("iorapd", 1071),
            Map.entry("gpu_service", 1072),
            Map.entry("network_stack", 1073),
            Map.entry("gsid", 1074),
            Map.entry("fsverity_cert", 1075),
            Map.entry("credstore", 1076),
            Map.entry("external_storage", 1077),
            Map.entry("ext_data_rw", 1078),
            Map.entry("ext_obb_rw", 1079),
            Map.entry("context_hub", 1080),
            Map.entry("virtualizationservice", 1081),
            Map.entry("artd", 1082),
            Map.entry("uwb", 1083),
            Map.entry("thread_network", 1084),
            Map.entry("diced", 1085),
            Map.entry("dmesgd", 1086),
            Map.entry("jc_weaver", 1087),
            Map.entry("jc_strongbox", 1088),
            Map.entry("jc_identitycred", 1089),
            Map.entry("sdk_sandbox", 1090),
            Map.entry("security_log_writer", 1091),
            Map.entry("prng_seeder", 1092),
            Map.entry("uprobestats", 1093),
            Map.entry("cros_ec", 1094),
            Map.entry("mmd", 1095),
            Map.entry("shell", 2000),
            Map.entry("cache", 2001),
            Map.entry("diag", 2002),
            Map.entry("net_bt_admin", 3001),
            Map.entry("net_bt", 3002),
            Map.entry("inet", 3003),
            Map.entry("net_raw", 3004),
            Map.entry("net_admin", 3005),
            Map.entry("net_bw_stats", 3006),
            Map.entry("net_bw_acct", 3007),
            Map.entry("readproc", 3009),
            Map.entry("wakelock", 3010),
            Map.entry("uhid", 3011),
            Map.entry("readtracefs", 3012),
            Map.entry("virtualmachine", 3013),
            Map.entry("everybody", 9997),
            Map.entry("misc", 9998),
            Map.entry("nobody", 9999));

    /** An app's id, {@code u0_a123}, or a fixed one of a user, {@code u10_system}. */
    private static final Pattern OF_USER = Pattern.compile("u(\\d{1,4})_(?:a(\\d{1,4})|(\\w+))");

    /** The id called {@code name} (a number is itself), or -1. */
    static int forName(String name) {
        if (name.matches("[0-9]{1,9}")) {
            return Integer.parseInt(name);
        }
        Integer id = IDS.get(name);
        if (id != null) {
            return id;
        }
        Matcher m = OF_USER.matcher(name);
        if (!m.matches()) {
            return -1;
        }
        int user = Integer.parseInt(m.group(1)) * 100000; // UserHandle.PER_USER_RANGE
        if (m.group(2) != null) {
            return user + Process.FIRST_APPLICATION_UID + Integer.parseInt(m.group(2));
        }
        id = IDS.get(m.group(3));
        return id != null ? user + id : -1;
    }
}
