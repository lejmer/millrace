"""One serial host worker. Only the Tk thread touches widgets."""
from concurrent.futures import ThreadPoolExecutor
import time


class Requests:
    def __init__(self, root, client, message, busy):
        self.busy = busy
        self.root = root
        self.client = client
        self.message = message
        self.pool = ThreadPoolExecutor(max_workers=1, thread_name_prefix="study")
        self.future = None
        self.cancelled = False
        self.read = False

    def submit(self, work, publish, *, read=True, phase="Working"):
        if self.future is not None:
            self.message.set("A request is in progress")
            return
        self.message.set(phase + "…")
        self.busy(True, read)
        self.read = read
        self.cancelled = False
        self.future = self.pool.submit(work)

        def poll():
            if not self.future.done():
                self.root.after(12, poll)
                return
            done, self.future = self.future, None
            self.busy(False, False)
            if self.cancelled:
                self.message.set("Read cancelled")
                return
            self.message.set("Ready")
            publish(done.result())

        self.root.after(0, poll)

    def cancel(self):
        if self.future is not None and self.read:
            self.cancelled = True
            if not self.future.cancel():
                self.client.cancel()
            self.message.set("Cancelling…")

    def close(self):
        self.cancel()
        self.pool.shutdown(wait=True)

    def drain(self, timeout=15):
        """Drive the real event loop during the withdrawn window checks."""
        deadline = time.monotonic() + timeout
        while self.future is not None:
            self.root.update()
            if time.monotonic() > deadline:
                raise TimeoutError("Host job did not finish")
            time.sleep(.002)
