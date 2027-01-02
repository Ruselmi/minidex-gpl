package com.example.m7bgallery;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.ImageView;
import android.widget.TextView;

public class MainActivity extends Activity {
    private static final int LAYOUT_MAIN = 0x7f020000;
    private static final int ID_CAPTION = 0x7f03000a;
    private static final int ID_SELECTION = 0x7f03000b;

    private static final int[] IMG_IDS = {
        0x7f030004, 0x7f030005, 0x7f030006,
        0x7f030007, 0x7f030008, 0x7f030009,
    };
    private static final int[] DRAWABLES = {
        0x7f040000, 0x7f040001, 0x7f040002,
        0x7f040003, 0x7f040004, 0x7f040005,
    };
    private static final String[] NAMES = {
        "Cat", "Sunset", "Mountain", "Forest", "Ocean", "Desert",
    };

    private ImageView[] images;
    private TextView caption;
    private TextView selection;

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(LAYOUT_MAIN);
        caption = (TextView) findViewById(ID_CAPTION);
        selection = (TextView) findViewById(ID_SELECTION);
        images = new ImageView[IMG_IDS.length];
        for (int i = 0; i < IMG_IDS.length; i++) {
            images[i] = (ImageView) findViewById(IMG_IDS[i]);
            images[i].setImageResource(DRAWABLES[i]);
            wire(i);
        }
        Log.i("Gallery", "ready cells=" + images.length + " caption=" + caption.getText());
    }

    private void wire(final int index) {
        images[index].setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                for (int j = 0; j < images.length; j++) {
                    images[j].setSelected(j == index);
                }
                String cell = "img" + (index + 1);
                caption.setText(NAMES[index]);
                selection.setText("selected=" + cell);
                Log.i("Gallery", "click " + cell + " name=" + NAMES[index] + " selected=" + (index + 1));
            }
        });
    }
}
