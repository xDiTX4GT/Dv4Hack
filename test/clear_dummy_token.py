from sqlalchemy import text
from backend.app.database import SessionLocal

db = SessionLocal()

db.execute(text("""
TRUNCATE TABLE licenses
RESTART IDENTITY;
"""))

db.commit()
db.close()

print("License berhasil dibersihkan.")