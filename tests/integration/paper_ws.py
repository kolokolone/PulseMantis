"""Tiny stdlib client for the offline image. Verify authenticated replay and revocation."""
import base64
import json
import os
import socket
import struct
from backtest import api

def subscribe(run_id, token, after):
    client = socket.create_connection(("127.0.0.1",8090),timeout=4)
    key=base64.b64encode(os.urandom(16)).decode()
    client.sendall(("GET /api/v1/ws HTTP/1.1\r\nHost: 127.0.0.1:8090\r\n"
        "Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n"
        f"Sec-WebSocket-Key: {key}\r\nAuthorization: Bearer {token}\r\n\r\n").encode())
    stream=client.makefile("rb")
    assert b" 101 " in stream.readline()
    while stream.readline().strip():
        pass
    body=json.dumps(dict(stream="paper",run_id=run_id,after=after)).encode()
    mask=os.urandom(4)
    client.sendall(bytes([129,128+len(body)])+mask+bytes(v^mask[i%4] for i,v in enumerate(body)))
    client.close()
    return stream

def receive(stream):
    header=stream.read(2)
    if not header or header[0]==136:
        return None
    size=header[1]&127
    if size==126:
        size=struct.unpack("!H",stream.read(2))[0]
    elif size==127:
        size=struct.unpack("!Q",stream.read(8))[0]
    return json.loads(stream.read(size))

def exercise(run_id,identity):
    token=identity["token"]
    items=api("paper/runs/"+run_id+"/events",token=token)["items"]
    with subscribe(run_id,token,0) as s:
        assert receive(s)["payload"]==items[0]
    with subscribe(run_id,token,items[0]["seq"]) as s:
        for item in items[1:]:
            assert receive(s)["payload"]==item
        api("agents/"+identity["id"]+"/revoke",{})
        assert receive(s) is None
    api("paper/runs/"+run_id,token=token,error="INVALID_TOKEN")
    print("PASS WS replay, cursor, disconnect on revocation")
