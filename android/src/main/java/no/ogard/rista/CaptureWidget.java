package no.ogard.rista;

import android.app.PendingIntent;
import android.appwidget.*;
import android.content.*;
import android.widget.RemoteViews;

public final class CaptureWidget extends AppWidgetProvider {
    @Override public void onUpdate(Context context, AppWidgetManager manager, int[] ids) {
        Intent intent = new Intent(context, MainActivity.class).setAction("no.ogard.rista.capture");
        RemoteViews views = new RemoteViews(context.getPackageName(), R.layout.capture);
        views.setOnClickPendingIntent(R.id.capture, PendingIntent.getActivity(context, 0, intent, PendingIntent.FLAG_IMMUTABLE));
        manager.updateAppWidget(ids, views);
    }
}
