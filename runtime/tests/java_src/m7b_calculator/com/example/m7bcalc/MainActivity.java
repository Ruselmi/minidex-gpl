package com.example.m7bcalc;

import android.app.Activity;
import android.os.Bundle;
import android.util.Log;
import android.view.View;
import android.widget.Button;
import android.widget.TextView;

public class MainActivity extends Activity {
    private static final int LAYOUT_MAIN = 0x7f020000;
    private static final int ID_DISPLAY = 0x7f030001;
    private static final int ID_ADD = 0x7f03000c;
    private static final int ID_SUB = 0x7f03000d;
    private static final int ID_MUL = 0x7f03000e;
    private static final int ID_DIV = 0x7f03000f;
    private static final int ID_CLEAR = 0x7f030010;
    private static final int ID_EQ = 0x7f030011;

    private static final int[] DIGIT_IDS = {
        0x7f030002, 0x7f030003, 0x7f030004, 0x7f030005, 0x7f030006,
        0x7f030007, 0x7f030008, 0x7f030009, 0x7f03000a, 0x7f03000b,
    };

    private TextView display;
    private String expr = "";

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(LAYOUT_MAIN);
        display = (TextView) findViewById(ID_DISPLAY);
        display.setText("0");

        for (int d = 0; d < DIGIT_IDS.length; d++) {
            final String digit = String.valueOf(d);
            ((Button) findViewById(DIGIT_IDS[d])).setOnClickListener(new View.OnClickListener() {
                @Override
                public void onClick(View v) {
                    if (expr.equals("0")) {
                        expr = "";
                    }
                    expr = expr + digit;
                    display.setText(expr);
                }
            });
        }
        wireOp(ID_ADD, "+");
        wireOp(ID_SUB, "-");
        wireOp(ID_MUL, "*");
        wireOp(ID_DIV, "/");

        ((Button) findViewById(ID_CLEAR)).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                expr = "";
                display.setText("0");
                Log.i("Calc", "clear");
            }
        });
        ((Button) findViewById(ID_EQ)).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                if (expr.length() == 0) {
                    return;
                }
                String result = evaluate(expr);
                String line = expr + "=" + result;
                display.setText(result);
                Log.i("Calc", line);
                expr = "";
            }
        });
        Log.i("Calc", "ready");
    }

    private void wireOp(int id, final String op) {
        ((Button) findViewById(id)).setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                if (expr.length() == 0) {
                    return;
                }
                char last = expr.charAt(expr.length() - 1);
                if (last == '+' || last == '-' || last == '*' || last == '/') {
                    expr = expr.substring(0, expr.length() - 1) + op;
                } else {
                    expr = expr + op;
                }
                display.setText(expr);
            }
        });
    }

    private static String evaluate(String s) {
        try {
            int[] pos = new int[1];
            double value = parseExpr(s, pos);
            if (pos[0] != s.length()) {
                return "Error";
            }
            if (Math.abs(value) < 1.0e15 && value == Math.floor(value)) {
                return String.valueOf((long) value);
            }
            return String.valueOf(value);
        } catch (RuntimeException e) {
            return "Error";
        }
    }

    private static double parseExpr(String s, int[] pos) {
        double value = parseTerm(s, pos);
        while (pos[0] < s.length()) {
            char c = s.charAt(pos[0]);
            if (c == '+') {
                pos[0]++;
                value += parseTerm(s, pos);
            } else if (c == '-') {
                pos[0]++;
                value -= parseTerm(s, pos);
            } else {
                break;
            }
        }
        return value;
    }

    private static double parseTerm(String s, int[] pos) {
        double value = parseNumber(s, pos);
        while (pos[0] < s.length()) {
            char c = s.charAt(pos[0]);
            if (c == '*') {
                pos[0]++;
                value *= parseNumber(s, pos);
            } else if (c == '/') {
                pos[0]++;
                double rhs = parseNumber(s, pos);
                if (rhs == 0.0) {
                    throw new ArithmeticException("div0");
                }
                value /= rhs;
            } else {
                break;
            }
        }
        return value;
    }

    private static double parseNumber(String s, int[] pos) {
        int start = pos[0];
        while (pos[0] < s.length()) {
            char c = s.charAt(pos[0]);
            if (c < '0' || c > '9') {
                break;
            }
            pos[0]++;
        }
        if (start == pos[0]) {
            throw new IllegalArgumentException("number");
        }
        return Double.parseDouble(s.substring(start, pos[0]));
    }
}
