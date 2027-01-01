package java.lang;

import java.util.List;

public final class ProcessBuilder {
    private List<String> command;
    private boolean redirectErrorStream;

    public ProcessBuilder(List<String> command) {
        this.command = command;
    }

    public ProcessBuilder(String... command) {
        this.command = new java.util.ArrayList<String>();
        for (int i = 0; i < command.length; i++) {
            this.command.add(command[i]);
        }
    }

    public ProcessBuilder redirectErrorStream(boolean redirectErrorStream) {
        this.redirectErrorStream = redirectErrorStream;
        return this;
    }

    public Process start() throws java.io.IOException {
        return null;
    }

    public List<String> command() {
        return command;
    }
}
