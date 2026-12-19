import json
from backend.app.database import SessionLocal
import backend.app.models

db = SessionLocal()

with open("script/backup.json") as f:
    data = json.load(f)

for row in data["users"]:  # sesuaikan nama tabel
    db.add(backend.app.models.User(**row))

db.commit()
db.close()