#!/usr/bin/env python3
"""Server socket virtio-input untuk crosvm.

crosvm mengharapkan program lain yang listen di unix socket lalu
menerima koneksinya dan mengirim struct virtio_input_event
(type:u16, code:u16, value:i32, little-endian, 8 byte).

Server ini membuka tiga socket (multi-touch, keyboard, mouse),
menerima koneksi crosvm, lalu menunggu file pemicu
/tmp/minidex-swipe muncul; saat itu ia mengirim urutan event
swipe ke atas (unlock) lewat socket multi-touch.
"""
import os
import socket
import struct
import sys
import threading
import time

EV_SYN, EV_KEY, EV_ABS = 0x00, 0x01, 0x03
SYN_REPORT = 0
BTN_TOUCH = 330
ABS_X, ABS_Y = 0, 1
ABS_MT_SLOT = 47
ABS_MT_TOUCH_MAJOR = 48
ABS_MT_POSITION_X = 53
ABS_MT_POSITION_Y = 54
ABS_MT_TRACKING_ID = 57

SOCKETS = {
    "touch": "/tmp/minidex-touch.sock",
    "keyboard": "/tmp/minidex-keyboard.sock",
    "mouse": "/tmp/minidex-mouse.sock",
}
TRIGGER = "/tmp/minidex-swipe"

conns = {}
lock = threading.Lock()


def ev(type_, code, value):
    return struct.pack("<HHi", type_, code, value)


def syn():
    return ev(EV_SYN, SYN_REPORT, 0)


def listen_one(name, path):
    if os.path.exists(path):
        os.unlink(path)
    srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    srv.bind(path)
    srv.listen(1)
    print(f"input_server: listen {name} di {path}", flush=True)
    conn, _ = srv.accept()
    with lock:
        conns[name] = conn
    print(f"input_server: crosvm terhubung ke {name}", flush=True)
    # tahan koneksi; buang data apa pun dari crosvm
    try:
        while conn.recv(4096):
            pass
    except OSError:
        pass


def send_touch(data):
    with lock:
        conn = conns.get("touch")
    if conn is None:
        print("input_server: socket touch belum terhubung!", flush=True)
        return False
    conn.sendall(data)
    return True


def swipe_up(x=640, y0=620, y1=120, steps=24, step_ms=16):
    # sentuh turun
    send_touch(
        ev(EV_ABS, ABS_MT_SLOT, 0)
        + ev(EV_ABS, ABS_MT_TRACKING_ID, 1)
        + ev(EV_KEY, BTN_TOUCH, 1)
        + ev(EV_ABS, ABS_MT_TOUCH_MAJOR, 10)
        + ev(EV_ABS, ABS_MT_POSITION_X, x)
        + ev(EV_ABS, ABS_MT_POSITION_Y, y0)
        + ev(EV_ABS, ABS_X, x)
        + ev(EV_ABS, ABS_Y, y0)
        + syn()
    )
    time.sleep(0.12)
    for i in range(1, steps + 1):
        y = int(y0 + (y1 - y0) * i / steps)
        send_touch(
            ev(EV_ABS, ABS_MT_POSITION_X, x)
            + ev(EV_ABS, ABS_MT_POSITION_Y, y)
            + ev(EV_ABS, ABS_X, x)
            + ev(EV_ABS, ABS_Y, y)
            + syn()
        )
        time.sleep(step_ms / 1000.0)
    time.sleep(0.05)
    # lepas
    send_touch(
        ev(EV_ABS, ABS_MT_TRACKING_ID, -1)
        + ev(EV_KEY, BTN_TOUCH, 0)
        + syn()
    )
    print("input_server: swipe unlock terkirim", flush=True)


def main():
    for name, path in SOCKETS.items():
        threading.Thread(target=listen_one, args=(name, path), daemon=True).start()
    print("input_server: siap, menunggu pemicu", TRIGGER, flush=True)
    while True:
        if os.path.exists(TRIGGER):
            os.unlink(TRIGGER)
            # dua kali swipe: pertama bangunkan/geser, kedua pastikan unlock
            swipe_up()
            time.sleep(1.5)
            swipe_up()
        time.sleep(0.2)


if __name__ == "__main__":
    sys.exit(main())
