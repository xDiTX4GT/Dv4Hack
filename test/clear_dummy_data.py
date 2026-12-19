from sqlalchemy import text
from backend.app.database import SessionLocal

db = SessionLocal()

try:
    db.execute(text("""
        TRUNCATE TABLE sale_logs, usage_logs
        RESTART IDENTITY;
    """))

    db.commit()
    print("SaleLog dan UsageLog berhasil dibersihkan.")
    print("ID akan dimulai lagi dari 1.")

except Exception as e:
    db.rollback()
    print("Error:", e)

finally:
    db.close()