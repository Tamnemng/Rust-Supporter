"""A window of our own to try desktop control on. Writes its text to the given file whenever it changes."""
import sys
import tkinter as tk

root = tk.Tk()
root.title("Nháp thử DeskDive")
root.geometry("520x260+200+160")
root.attributes("-topmost", True)
box = tk.Text(root, font=("Segoe UI", 20))
box.pack(fill="both", expand=True)
box.insert("1.0", "abcX")


def save():
    with open(sys.argv[1], "w", encoding="utf8", newline="") as f:
        f.write(box.get("1.0", "end-1c"))
    root.after(200, save)


save()
root.lift()
root.after(240000, root.destroy)
root.mainloop()
