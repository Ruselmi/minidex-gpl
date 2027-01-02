package com.example.glprobe;

import android.app.Activity;
import android.opengl.GLES20;
import android.opengl.GLSurfaceView;
import android.os.Bundle;
import android.util.Log;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.FloatBuffer;

import javax.microedition.khronos.egl.EGLConfig;
import javax.microedition.khronos.opengles.GL10;

public class GlActivity extends Activity {
    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        GLSurfaceView view = new GLSurfaceView(this);
        view.setEGLContextClientVersion(2);
        view.setRenderer(new ProbeRenderer());
        setContentView(view);
    }

    private static final class ProbeRenderer implements GLSurfaceView.Renderer {
        private static final String VERTEX_SHADER =
                "attribute vec4 aPosition;\n" +
                "void main() {\n" +
                "    gl_Position = aPosition;\n" +
                "}\n";

        private static final String FRAGMENT_SHADER =
                "precision mediump float;\n" +
                "uniform vec4 uColor;\n" +
                "void main() {\n" +
                "    gl_FragColor = uColor;\n" +
                "}\n";

        private static final float[] TRIANGLE = {
                0.0f, 0.7f, 0.0f,
                -0.7f, -0.5f, 0.0f,
                0.7f, -0.5f, 0.0f
        };

        private final FloatBuffer vertices;
        private int program;
        private int positionHandle;
        private int colorHandle;

        ProbeRenderer() {
            ByteBuffer bytes = ByteBuffer.allocateDirect(TRIANGLE.length * 4);
            bytes.order(ByteOrder.nativeOrder());
            vertices = bytes.asFloatBuffer();
            vertices.put(TRIANGLE);
            vertices.position(0);
        }

        @Override
        public void onSurfaceCreated(GL10 unused, EGLConfig config) {
            GLES20.glClearColor(0.05f, 0.75f, 0.90f, 1.0f);

            int vertexShader = compileShader(GLES20.GL_VERTEX_SHADER, VERTEX_SHADER);
            int fragmentShader = compileShader(GLES20.GL_FRAGMENT_SHADER, FRAGMENT_SHADER);
            program = GLES20.glCreateProgram();
            GLES20.glAttachShader(program, vertexShader);
            GLES20.glAttachShader(program, fragmentShader);
            GLES20.glLinkProgram(program);

            int[] linked = new int[1];
            GLES20.glGetProgramiv(program, GLES20.GL_LINK_STATUS, linked, 0);
            if (linked[0] == 0) {
                String message = GLES20.glGetProgramInfoLog(program);
                GLES20.glDeleteProgram(program);
                Log.e("M6GL", "program link failed: " + message);
                throw new IllegalStateException("GL program link failed: " + message);
            }

            positionHandle = GLES20.glGetAttribLocation(program, "aPosition");
            colorHandle = GLES20.glGetUniformLocation(program, "uColor");
            GLES20.glEnableVertexAttribArray(positionHandle);
            GLES20.glVertexAttribPointer(
                    positionHandle, 3, GLES20.GL_FLOAT, false, 0, vertices);
            Log.i("M6GL", "ready");
        }

        @Override
        public void onSurfaceChanged(GL10 unused, int width, int height) {
            GLES20.glViewport(0, 0, width, height);
        }

        @Override
        public void onDrawFrame(GL10 unused) {
            GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT);
            GLES20.glUseProgram(program);
            GLES20.glUniform4f(colorHandle, 1.0f, 0.45f, 0.10f, 1.0f);
            GLES20.glVertexAttribPointer(
                    positionHandle, 3, GLES20.GL_FLOAT, false, 0, vertices);
            GLES20.glEnableVertexAttribArray(positionHandle);
            GLES20.glDrawArrays(GLES20.GL_TRIANGLES, 0, 3);
        }

        private static int compileShader(int type, String source) {
            int shader = GLES20.glCreateShader(type);
            GLES20.glShaderSource(shader, source);
            GLES20.glCompileShader(shader);
            int[] compiled = new int[1];
            GLES20.glGetShaderiv(shader, GLES20.GL_COMPILE_STATUS, compiled, 0);
            if (compiled[0] == 0) {
                String message = GLES20.glGetShaderInfoLog(shader);
                GLES20.glDeleteShader(shader);
                Log.e("M6GL", "shader compile failed: " + message);
                throw new IllegalStateException("GL shader compile failed: " + message);
            }
            return shader;
        }
    }
}
