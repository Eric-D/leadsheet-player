package io.github.ericd.leadsheet;

import android.Manifest;
import android.app.Activity;
import android.content.ClipData;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.util.Base64;
import android.view.WindowManager;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Toast;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;
import java.util.concurrent.ConcurrentLinkedQueue;

/**
 * Shows the web app bundled in the APK. This class only adds what a page cannot
 * do here: receive songs from other apps, save files, use the camera, keep the
 * screen on.
 * The page's side of it is in web/index.html (window.AndroidApp).
 */
public class MainActivity extends Activity {
    /** Never reached over the network; https so that the page has its storage. */
    private static final String HOST = "app.leadsheet.invalid";
    private static final int OPEN = 1, SAVE = 2, CAMERA = 3;
    private static final String[] VIDEO = {PermissionRequest.RESOURCE_VIDEO_CAPTURE};
    private static final int MAX_SONG = 8 << 20;

    private WebView web;
    /** Songs waiting for the page, as {name, b64}. */
    private final ConcurrentLinkedQueue<String> songs = new ConcurrentLinkedQueue<>();
    /** What the save dialog is about to write. */
    private byte[] toSave;
    /** The page waits for the camera while Android asks the user. */
    private PermissionRequest camera;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        // Only in the test build (DEBUG=1 android/build.sh).
        WebView.setWebContentsDebuggingEnabled((getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0);
        web = new WebView(this);
        web.setBackgroundColor(0xff1b1b20);
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        web.addJavascriptInterface(new Bridge(), "AndroidApp");
        web.setWebViewClient(new Client());
        web.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onPermissionRequest(PermissionRequest r) {
                if (!Arrays.asList(r.getResources()).contains(VIDEO[0])) {
                    r.deny();
                } else if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                    r.grant(VIDEO);
                } else {
                    camera = r;
                    requestPermissions(new String[] {Manifest.permission.CAMERA}, CAMERA);
                }
            }
        });
        setContentView(web);
        web.loadUrl("https://" + HOST + "/index.html");
        // Not when reopened from the recent apps: that song was already received.
        boolean again = (getIntent().getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0;
        if (state == null && !again) receive(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        receive(intent);
    }

    /** Back leaves the app without closing it: the song stays as it was. */
    @Override
    public void onBackPressed() {
        moveTaskToBack(true);
    }

    @Override
    protected void onDestroy() {
        web.destroy();
        super.onDestroy();
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if (request == SAVE) {
            byte[] bytes = toSave;
            toSave = null;
            if (result == RESULT_OK && data != null && data.getData() != null && bytes != null) save(data.getData(), bytes);
        } else if (request == OPEN && result == RESULT_OK && data != null) {
            receive(data);
        }
    }

    @Override
    public void onRequestPermissionsResult(int request, String[] names, int[] results) {
        if (request != CAMERA || camera == null) return;
        if (results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED) camera.grant(VIDEO);
        else camera.deny();
        camera = null;
    }

    /** Queue every file of an intent (opened, shared or picked) for the page. */
    private void receive(Intent intent) {
        Set<Uri> uris = new LinkedHashSet<>();
        if (intent.getData() != null) uris.add(intent.getData());
        ClipData clip = intent.getClipData();
        for (int i = 0; clip != null && i < clip.getItemCount(); i++) uris.add(clip.getItemAt(i).getUri());
        if (Intent.ACTION_SEND.equals(intent.getAction())) {
            uris.add(intent.<Uri>getParcelableExtra(Intent.EXTRA_STREAM));
        } else if (Intent.ACTION_SEND_MULTIPLE.equals(intent.getAction())) {
            List<Uri> list = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (list != null) uris.addAll(list);
        }
        List<Uri> files = new ArrayList<>();
        for (Uri u : uris) if (u != null && "content".equals(u.getScheme())) files.add(u);
        if (files.isEmpty()) return;
        new Thread(() -> {
            int failed = 0;
            for (Uri u : files) {
                try {
                    String b64 = Base64.encodeToString(read(u), Base64.NO_WRAP);
                    songs.add(new JSONObject().put("name", nameOf(u)).put("b64", b64).toString());
                } catch (IOException | JSONException | RuntimeException e) {
                    failed++;
                }
            }
            int bad = failed;
            runOnUiThread(() -> {
                if (bad > 0) toast("Impossible de lire " + (bad == 1 ? "un fichier" : bad + " fichiers"));
                // No-op while the page is loading: it asks by itself once ready.
                if (!isDestroyed()) web.evaluateJavascript("window.__takeSongs && window.__takeSongs()", null);
            });
        }).start();
    }

    private byte[] read(Uri uri) throws IOException {
        try (InputStream in = getContentResolver().openInputStream(uri)) {
            if (in == null) throw new IOException("no stream");
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buf = new byte[16384];
            for (int n; (n = in.read(buf)) > 0; ) {
                out.write(buf, 0, n);
                if (out.size() > MAX_SONG) throw new IOException("too big");
            }
            return out.toByteArray();
        }
    }

    private String nameOf(Uri uri) {
        try (Cursor c = getContentResolver().query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst() && c.getString(0) != null) return c.getString(0);
        } catch (RuntimeException e) {
            // The name is only cosmetic.
        }
        String last = uri.getLastPathSegment();
        return last == null ? "morceau" : last.substring(last.lastIndexOf('/') + 1);
    }

    private void save(Uri uri, byte[] bytes) {
        new Thread(() -> {
            String msg = "Fichier enregistré";
            try (OutputStream out = getContentResolver().openOutputStream(uri)) {
                if (out == null) throw new IOException("no stream");
                out.write(bytes);
            } catch (IOException | RuntimeException e) {
                msg = "Impossible d'enregistrer le fichier";
            }
            String m = msg;
            runOnUiThread(() -> toast(m));
        }).start();
    }

    private void toast(String text) {
        Toast.makeText(this, text, Toast.LENGTH_LONG).show();
    }

    private void start(Intent intent, int request) {
        try {
            startActivityForResult(intent, request);
        } catch (RuntimeException e) { // no file manager, or forbidden on this account
            toast("Aucune application de fichiers disponible");
        }
    }

    /** Called from the page, on a background thread. */
    private class Bridge {
        /** Next waiting song as JSON, or "". */
        @JavascriptInterface
        public String nextSong() {
            String s = songs.poll();
            return s == null ? "" : s;
        }

        @JavascriptInterface
        public void openFiles() {
            Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("*/*")
                    .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
            runOnUiThread(() -> start(i, OPEN));
        }

        @JavascriptInterface
        public void saveFile(String name, String type, String b64) {
            byte[] bytes = Base64.decode(b64, Base64.DEFAULT);
            Intent i = new Intent(Intent.ACTION_CREATE_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(type)
                    .putExtra(Intent.EXTRA_TITLE, name);
            runOnUiThread(() -> {
                toSave = bytes;
                start(i, SAVE);
            });
        }

        @JavascriptInterface
        public void setPlaying(boolean playing) {
            runOnUiThread(() -> {
                int flag = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON;
                if (playing) getWindow().addFlags(flag);
                else getWindow().clearFlags(flag);
            });
        }
    }

    /**
     * Serves the files of the APK. The only network access let through is the
     * shared space (cloud.push / cloud.pull in web/index.html): no browsing.
     */
    private class Client extends WebViewClient {
        @Override
        public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest req) {
            Uri u = req.getUrl();
            if (!"https".equals(u.getScheme())) return null; // blob:, data:
            String path = u.getPath() == null ? "" : u.getPath();
            if (HOST.equals(u.getHost()) && path.length() > 1) {
                try {
                    return new WebResourceResponse(type(path), "utf-8", getAssets().open("www" + path));
                } catch (IOException e) {
                    // Not in the APK: 404 below.
                }
            }
            if (!HOST.equals(u.getHost()) && path.startsWith("/rest/v1/rpc/space_")) return null;
            return new WebResourceResponse("text/plain", "utf-8", 404, "Not Found", java.util.Collections.<String, String>emptyMap(), new ByteArrayInputStream(new byte[0]));
        }

        @Override
        public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest req) {
            return !HOST.equals(req.getUrl().getHost());
        }

        /** Android killed the page (low memory): start it again. */
        @Override
        public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            recreate();
            return true;
        }

        private String type(String path) {
            switch (path.substring(path.lastIndexOf('.') + 1)) {
                case "html": return "text/html";
                case "js": return "text/javascript";
                case "wasm": return "application/wasm";
                case "json": return "application/json";
                case "svg": return "image/svg+xml";
                default: return "application/octet-stream";
            }
        }
    }
}
