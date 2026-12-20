package com.bakaswipe.app;

import android.app.Activity;
import android.app.NativeActivity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

/**
 * Receives bakaswipe://oauth?... from the browser. NativeActivity doesn't forward onNewIntent
 * to native code: the URL is dropped into filesDir/oauth_redirect (read by the Rust app), then
 * the main activity is brought back to the foreground.
 */
public final class OAuthRedirectActivity extends Activity {
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Uri data = getIntent() != null ? getIntent().getData() : null;
        if (data != null) {
            File tmp = new File(getFilesDir(), "oauth_redirect.tmp");
            try (FileOutputStream out = new FileOutputStream(tmp)) {
                out.write(data.toString().getBytes(StandardCharsets.UTF_8));
            } catch (IOException ignored) {
                // the user can start the sign-in again
            }
            tmp.renameTo(new File(getFilesDir(), "oauth_redirect"));
        }
        Intent main = new Intent(this, NativeActivity.class);
        main.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        startActivity(main);
        finish();
    }
}
