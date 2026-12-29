"""Stand-in for the Slack window: Ctrl+K switcher, titled chats, Enter sends to a log file."""
import sys
import tkinter as tk

log = open(sys.argv[1], "w", encoding="utf8")
root = tk.Tk()
root.geometry("420x220+40+40")
root.title("Khác (DM) - W - Slack")
search, box = tk.Entry(root), tk.Text(root, height=8)
search.pack(fill="x")
box.pack(fill="both")


def pick(_):
    name = search.get()
    search.delete(0, "end")
    if name != "Người Lạ":
        root.title(f"{name} (DM) - W - 2 new items - Slack")
    box.delete("1.0", "end")
    if name == "Nháp Dở":
        box.insert("1.0", "đang soạn dở ")
    box.focus_force()
    return "break"


def sent(_):
    log.write(repr((root.title().split(" (")[0], box.get("1.0", "end-1c"))) + "\n")
    log.flush()
    box.delete("1.0", "end")
    return "break"


def select(_):
    if box.get("1.0", "end-1c"):
        box.tag_add("sel", "1.0", "end-1c")
    return "break"


root.bind("<Control-k>", lambda _: (search.focus_force(), "break")[1])
search.bind("<Return>", pick)
box.bind("<Return>", sent)
box.bind("<Control-a>", select)
box.bind("<Control-k>", lambda _: (search.focus_force(), "break")[1])


def left():
    """What is in the box now, for the test to look at."""
    with open(sys.argv[1] + ".box", "w", encoding="utf8") as f:
        f.write(box.get("1.0", "end-1c"))
    root.after(100, left)


left()
root.after(90000, root.destroy)
root.mainloop()
