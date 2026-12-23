"""A model on the host's loopback for a session there: every message gets the same answer, as Anthropic streams it."""

import http.server
import json

EVENTS = [
    {"type": "message_start", "message": {"id": "host", "usage": {"input_tokens": 100}}},
    {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
    {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Pears are ripe on the host."}},
    {"type": "content_block_stop", "index": 0},
    {"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 10}},
    {"type": "message_stop"},
]


class Model(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        self.rfile.read(int(self.headers["content-length"]))
        self.send_response(200)
        self.send_header("content-type", "text/event-stream")
        self.end_headers()
        self.wfile.write("".join(f"data: {json.dumps(event)}\n\n" for event in EVENTS).encode())


http.server.ThreadingHTTPServer(("127.0.0.1", 6791), Model).serve_forever()
