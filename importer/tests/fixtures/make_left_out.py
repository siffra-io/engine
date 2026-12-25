"""Writes left_out.xlsx: the seven functions Grid leaves out (R245), each
with Excel's saved result, for tests/import.rs.

Run with `python3 make_left_out.py` from this folder.
"""
import zipfile

MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PACKAGE = "http://schemas.openxmlformats.org/package/2006"
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
SHEET_TYPE = "application/vnd.openxmlformats-officedocument.spreadsheetml"

CT = (HEAD + f'<Types xmlns="{PACKAGE}/content-types">'
      '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
      '<Default Extension="xml" ContentType="application/xml"/>'
      f'<Override PartName="/xl/workbook.xml" ContentType="{SHEET_TYPE}.sheet.main+xml"/>'
      f'<Override PartName="/xl/worksheets/sheet1.xml" ContentType="{SHEET_TYPE}.worksheet+xml"/></Types>')
RELS = (HEAD + f'<Relationships xmlns="{PACKAGE}/relationships">'
        f'<Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>')
WB = (HEAD + f'<workbook xmlns="{MAIN}" xmlns:r="{REL}">'
      '<sheets><sheet name="Scores" sheetId="1" r:id="rId1"/></sheets></workbook>')
WB_RELS = (HEAD + f'<Relationships xmlns="{PACKAGE}/relationships">'
           f'<Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>')

# Over 1, 2 and 6: the mean, the largest and smallest, and the spreads.
RESULTS = [("AVERAGEA", 3), ("MAXA", 6), ("MINA", 1), ("STDEVA", 7 ** 0.5),
           ("STDEVPA", (14 / 3) ** 0.5), ("VARA", 7), ("VARPA", 14 / 3)]
rows = []
for r, (name, result) in enumerate(RESULTS, start=1):
    number = f'<c r="A{r}"><v>{[1, 2, 6][r - 1]}</v></c>' if r <= 3 else ""
    rows.append(f'<row r="{r}">{number}<c r="B{r}"><f>{name}($A$1:$A$3)</f><v>{result}</v></c></row>')
SHEET = HEAD + f'<worksheet xmlns="{MAIN}"><sheetData>{"".join(rows)}</sheetData></worksheet>'

with zipfile.ZipFile("left_out.xlsx", "w", zipfile.ZIP_DEFLATED) as z:
    for name, text in [
        ("[Content_Types].xml", CT), ("_rels/.rels", RELS), ("xl/workbook.xml", WB),
        ("xl/_rels/workbook.xml.rels", WB_RELS), ("xl/worksheets/sheet1.xml", SHEET),
    ]:
        # A fixed date, so the file is the same each time it is made.
        info = zipfile.ZipInfo(name, date_time=(2026, 12, 25, 0, 0, 0))
        z.writestr(info, text, zipfile.ZIP_DEFLATED)
