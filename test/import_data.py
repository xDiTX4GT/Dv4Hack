import json
from backend.app.database import SessionLocal, engine
from backend import models

models.Base.metadata.create_all(bind=engine)

db = SessionLocal()

with open("/xditt4gt.json") as f:
    data = json.load(f)

for item in data["licenses"]:
    existing = db.query(models.License).filter_by(code=item["code"]).first()
    
    if not existing:
        lic = models.License(**item)
        db.add(lic)

db.commit()
db.close()

print("✅ Data berhasil diimport")