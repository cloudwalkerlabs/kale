package io.cloudwalkerlabs.kale;

import android.content.Context;
import android.content.res.ColorStateList;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.RadioButton;
import android.widget.RadioGroup;

/** Keeps page views attached and exposes the active page through native radio tabs. */
public final class KaleTabView extends LinearLayout {
    private static final int MODE_SYSTEM = -1;
    private static final int MODE_DARK = 1;

    private final FrameLayout pages;
    private final RadioGroup tabs;
    private final KaleWindowLayout tabBar;
    private int colorSchemeOverride = MODE_SYSTEM;
    private ColorStateList defaultTabTextColors;

    public KaleTabView(Context context) {
        super(context);
        setOrientation(VERTICAL);
        pages = new FrameLayout(context);
        addView(pages, new LayoutParams(LayoutParams.MATCH_PARENT, 0, 1));
        tabs = new RadioGroup(context);
        tabs.setOrientation(HORIZONTAL);
        tabBar = new KaleWindowLayout(context);
        tabBar.connectPage(0, false);
        tabBar.addView(tabs, new FrameLayout.LayoutParams(
                LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT));
        addView(tabBar, new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT));
    }

    public void addTab(String title, View page, NativeCallback callback) {
        page.setVisibility(GONE);
        pages.addView(page, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        RadioButton tab = new RadioButton(getContext());
        tab.setId(View.generateViewId());
        tab.setText(title);
        tab.setOnClickListener(callback);
        if (defaultTabTextColors == null) {
            defaultTabTextColors = tab.getTextColors();
        }
        if (colorSchemeOverride != MODE_SYSTEM) {
            tab.setTextColor(colorSchemeOverride == MODE_DARK ? 0xFFE6E1E5 : 0xFF1C1B1F);
        }
        tabs.addView(tab, new RadioGroup.LayoutParams(0, LayoutParams.WRAP_CONTENT, 1));
    }

    public void applyColorSchemeOverride(int mode) {
        colorSchemeOverride = mode;
        if (mode == MODE_SYSTEM) {
            tabBar.setBackground(null);
            for (int i = 0; i < tabs.getChildCount(); i++) {
                View child = tabs.getChildAt(i);
                if (child instanceof RadioButton tab && defaultTabTextColors != null) {
                    tab.setTextColor(defaultTabTextColors);
                }
            }
            return;
        }
        boolean dark = mode == MODE_DARK;
        tabBar.setBackgroundColor(dark ? 0xFF1C1B1F : 0xFFF5F5F5);
        int textColor = dark ? 0xFFE6E1E5 : 0xFF1C1B1F;
        for (int i = 0; i < tabs.getChildCount(); i++) {
            View child = tabs.getChildAt(i);
            if (child instanceof RadioButton tab) {
                tab.setTextColor(textColor);
            }
        }
    }

    public void selectTab(int selected) {
        tabs.check(tabs.getChildAt(selected).getId());
        for (int index = 0; index < pages.getChildCount(); index++) {
            pages.getChildAt(index).setVisibility(index == selected ? VISIBLE : GONE);
        }
    }
}
