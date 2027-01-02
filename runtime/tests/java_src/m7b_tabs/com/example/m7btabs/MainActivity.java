package com.example.m7btabs;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

public class MainActivity extends Activity {
    private static final int LAYOUT_MAIN = 0x7f020000;
    private static final int ID_TAB1 = 0x7f030001;
    private static final int ID_TAB2 = 0x7f030002;
    private static final int ID_TAB3 = 0x7f030003;
    private static final int ID_PANEL1 = 0x7f030004;
    private static final int ID_PANEL2 = 0x7f030005;
    private static final int ID_PANEL3 = 0x7f030006;
    private static final int ID_STATUS = 0x7f03000a;

    private static final String[] TAB_NAMES = {"home", "search", "profile"};

    private Button[] tabs;
    private LinearLayout[] panels;
    private TextView status;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(LAYOUT_MAIN);
        tabs = new Button[] {
            (Button) findViewById(ID_TAB1),
            (Button) findViewById(ID_TAB2),
            (Button) findViewById(ID_TAB3),
        };
        panels = new LinearLayout[] {
            (LinearLayout) findViewById(ID_PANEL1),
            (LinearLayout) findViewById(ID_PANEL2),
            (LinearLayout) findViewById(ID_PANEL3),
        };
        status = (TextView) findViewById(ID_STATUS);
        for (int i = 0; i < tabs.length; i++) {
            final int index = i;
            tabs[i].setOnClickListener(new View.OnClickListener() {
                @Override
                public void onClick(View v) {
                    showTab(index);
                }
            });
        }
        showTab(0);
    }

    private void showTab(int active) {
        for (int i = 0; i < panels.length; i++) {
            panels[i].setVisibility(i == active ? View.VISIBLE : View.GONE);
            tabs[i].setSelected(i == active);
        }
        status.setText("tab=" + TAB_NAMES[active] + " sel=" + (active + 1));
        Log.i("Tabs", "show tab=" + TAB_NAMES[active]
                + " vis=" + panels[0].getVisibility()
                + "/" + panels[1].getVisibility()
                + "/" + panels[2].getVisibility()
                + " sel=" + (active + 1));
    }
}
