#!/usr/bin/env python3
"""Prova real em TCP loopback; nenhuma conexão externa, nenhum arquivo do jogo."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import argparse
import os
import socket
import subprocess
import threading
import time

class Handler(BaseHTTPRequestHandler):
    tentativas = 0
    lock = threading.Lock()
    def log_message(self, *args):
        pass
    def responder(self, status, body, tag):
        self.send_response(status)
        self.send_header('Content-Length', str(len(body)))
        self.send_header('X-Fruki-Resposta', tag)
        self.end_headers()
        try:
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError):
            pass
    def do_GET(self):
        if self.path == '/texto' and self.headers.get('X-Fruki-Prova') == 'teste':
            self.responder(200, b'Fruki local', 'texto')
        elif self.path == '/drop':
            self.close_connection = True
            self.connection.shutdown(socket.SHUT_RDWR)
        elif self.path == '/slow':
            time.sleep(3)
            try:
                self.responder(200, b'atrasado', 'slow')
            except (BrokenPipeError, ConnectionResetError):
                pass
        elif self.path == '/retry':
            with Handler.lock:
                Handler.tentativas += 1
                numero = Handler.tentativas
            self.responder(503 if numero == 1 else 200, b'tente' if numero == 1 else b'recuperado', 'retry')
        else:
            self.responder(404, b'ausente', '404')
    def do_POST(self):
        if self.path != '/echo' or self.headers.get('X-Fruki-Prova') != 'teste':
            self.responder(400, b'erro', '400')
            return
        length = int(self.headers.get('Content-Length', '-1'))
        if not 0 <= length <= 4096:
            self.responder(400, b'erro', '400')
            return
        self.responder(201, self.rfile.read(length), 'echo')

def main():
    p = argparse.ArgumentParser()
    p.add_argument('cliente', type=lambda v: Path(v).resolve(strict=True))
    p.add_argument('--sem-timeout', action='store_true', help='WinHTTP do Wine; o resultado fica incompleto')
    arg = p.parse_args()
    fim = 'FRUKI_HTTP_LOOPBACK_' + ('INCOMPLETO' if arg.sem_timeout else 'OK')
    with ThreadingHTTPServer(('127.0.0.1', 0), Handler) as s:
        thread = threading.Thread(target=s.serve_forever, daemon=True)
        thread.start()
        try:
            env = os.environ.copy()
            for key in list(env):
                if key.lower() in ('http_proxy', 'https_proxy', 'all_proxy'):
                    env.pop(key)
            env['NO_PROXY'] = '127.0.0.1,localhost'
            proc = subprocess.run([str(arg.cliente), str(s.server_port)] + ['sem-timeout'] * arg.sem_timeout, env=env, timeout=30,
                                  text=True, capture_output=True)
            print(proc.stdout, end='')
            if proc.stderr:
                print(proc.stderr, end='')
            if proc.returncode or fim not in proc.stdout.splitlines() or Handler.tentativas != 2:
                raise SystemExit(1)
        finally:
            s.shutdown()
            thread.join()
if __name__ == '__main__':
    main()
