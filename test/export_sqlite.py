import sqlite3
import json

conn = sqlite3.connect("backend/licenses.db")
cursor = conn.cursor()

tables = cursor.execute(
    "SELECT name FROM sqlite_master WHERE type='table';"
).fetchall()

data = {}

for (table,) in tables:
    rows = cursor.execute(f"SELECT * FROM {table}").fetchall()
    cols = [c[0] for c in cursor.description]
    data[table] = [dict(zip(cols, row)) for row in rows]

with open("script/backup.json", "w") as f:
    json.dump(data, f, indent=4)

print("Export selesai → backup.json")