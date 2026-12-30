package io.github.ruselmi.minidex;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.view.Gravity;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * MiniDeX launcher APK: pembungkus/info untuk MiniDeX (Android 17
 * ultralight + crosvm). Image dan crosvm berjalan di host Linux/Windows;
 * APK ini bukan image-nya dan tidak menjalankan Android di dalam Android.
 */
public class MainActivity extends Activity {
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setGravity(Gravity.CENTER);
        root.setPadding(48, 48, 48, 48);

        TextView title = new TextView(this);
        title.setText("MiniDeX");
        title.setTextSize(32);
        title.setGravity(Gravity.CENTER);
        root.addView(title);

        TextView body = new TextView(this);
        body.setText("Android 17 ultralight + crosvm untuk host Linux (KVM) "
                + "dan Windows (WHPX).\n\n"
                + "Boot Android 17 terbukti di GitHub Actions "
                + "(run 52790270040, boot_completed 46,7 detik, lock screen).\n\n"
                + "APK ini pembungkus/launcher info saja: unduh paket "
                + "EXE/.deb/AppImage/Flatpak dan image ultralight dari "
                + "GitHub Releases untuk menjalankan MiniDeX di komputer.");
        body.setGravity(Gravity.CENTER);
        body.setPadding(0, 32, 0, 32);
        root.addView(body);

        Button open = new Button(this);
        open.setText("Buka GitHub Releases MiniDeX");
        open.setOnClickListener(v -> startActivity(new Intent(
                Intent.ACTION_VIEW,
                Uri.parse("https://github.com/Ruselmi/minidex-gpl/releases"))));
        root.addView(open);

        setContentView(root);
    }
}
