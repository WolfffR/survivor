package com.wolf.survivor;

import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.RectF;
import android.graphics.Typeface;

/** Карточки рисуются в тех же координатах, в которых обрабатывается касание. */
final class ChoiceOverlay {
    private final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
    private volatile RectF[] hits = new RectF[0];
    private static final int IVORY = 0xfff1e7ce;

    private void text(Canvas c, String s, float x, float y, float size,
                      float max, int color, boolean bold) {
        p.setColor(color);
        p.setTypeface(bold ? Typeface.DEFAULT_BOLD : Typeface.DEFAULT);
        p.setTextSize(size);
        float len = p.measureText(s);
        if (len > max) p.setTextSize(size * max / len);
        c.drawText(s, x, y, p);
    }

    private void brush(Canvas c, float x, float y, float w, float u, int color) {
        p.setColor(color);
        for (int i = 0; i < 5; i++) {
            p.setStrokeWidth(u * (i == 2 ? 3 : 1));
            c.drawLine(x + (i % 3) * u * 7, y + i * u,
                    x + w - i * u * 3, y + (i - 3) * u, p);
        }
    }

    RectF[] draw(Canvas c, ChoiceMenu m, int w, int h) {
        if (m == null || m.isEmpty()) {
            hits = new RectF[0];
            return hits;
        }
        boolean chest = m.keys[0].startsWith("chest:");
        boolean perk = m.keys[0].startsWith("perk:");
        int accent = chest ? 0xffffbf58 : perk ? 0xffc39af7 : 0xff73dfcb;
        int panel = chest ? 0xff33271c : perk ? 0xff272135 : 0xff192a2b;
        int n = m.keys.length;
        float u = Math.min(w / 360f, h / (230f + n * 79f));
        float left = (w - 312 * u) / 2;
        float top = (h - n * 79 * u) / 2 + 38 * u;
        c.drawColor(0xd907090e);
        text(c, chest ? "ТРОФЕЙ" : perk ? "МАГИЯ   /   VII" : "РАЗВИТИЕ",
                left, top - 69*u, 11*u, 300*u, accent, true);
        text(c, chest ? "Сундук открыт" : perk ? "Выбери перк" : "Выбери улучшение",
                left, top - 34*u, 28*u, 312*u, IVORY, true);
        brush(c, left, top - 17*u, 312*u, u, accent);
        RectF[] out = new RectF[n];
        for (int i=0; i<n; i++) {
            float y=top + i*79*u;
            RectF r = new RectF(left,y,w-left,y+69*u);
            out[i]=r;
            p.setColor(panel);
            c.drawRect(r,p);
            p.setColor(accent);
            p.setStrokeWidth(2*u);
            float x=left+26*u, mid=y+34*u;
            if (chest) {
                c.drawRect(x-11*u,mid-7*u,x+11*u,mid+8*u,p);
                p.setColor(panel);
                c.drawLine(x-11*u,mid-u,x+11*u,mid-u,p);
                c.drawLine(x,mid-2*u,x,mid+4*u,p);
            } else {
                for (int side : new int[]{-1,1}) {
                    c.drawLine(x,mid-14*u,x+side*10*u,mid,p);
                    c.drawLine(x+side*10*u,mid,x,mid+14*u,p);
                }
                if (perk) c.drawLine(x-13*u,mid+10*u,x+13*u,mid-10*u,p);
                else c.drawCircle(x,mid,3*u,p);
            }
            int split=m.labels[i].indexOf('|');
            String a=split<0?m.labels[i]:m.labels[i].substring(0,split);
            String b=split<0?"Усиление героя":m.labels[i].substring(split+1);
            text(c,a,left+51*u,y+29*u,17*u,248*u,IVORY,true);
            text(c,b,left+51*u,y+51*u,13*u,248*u,accent,false);
            brush(c,left,y+68*u,66*u,0.55f*u,accent);
        }
        text(c, chest ? "Забери одну реликвию" : perk ? "Выбор действует до конца забега" : "На VII уровне откроются два перка",
                left,top+(n*79+14)*u,12*u,312*u,0xffb7b2a7,false);
        hits=out;
        return out;
    }

    int hitTest(float x, float y) {
        RectF[] current=hits;
        for (int i=0;i<current.length;i++) if (current[i].contains(x,y)) return i;
        return -1;
    }
    boolean isActive() {return hits.length>0;}
}
