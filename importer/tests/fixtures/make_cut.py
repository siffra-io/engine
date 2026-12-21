"""Writes cut.xlsx: the step 3 cut in one small sheet.

Run with `python3 make_cut.py` from this folder. Two label and value
pairs standing alone (glued into Inputs), a titled table, and a second
table stacked right under the first. A count read across both tables
(written in two parts, so they stay apart).
"""
import zipfile

CT = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"""
RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"""
WB = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="Plan" sheetId="1" r:id="rId1"/></sheets>
</workbook>"""
WB_RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"""


def t(ref, text):
    return f'<c r="{ref}" t="inlineStr"><is><t>{text}</t></is></c>'


def n(ref, value):
    return f'<c r="{ref}"><v>{value}</v></c>'


def f(ref, formula, value):
    return f'<c r="{ref}"><f>{formula}</f><v>{value}</v></c>'


def row(r, *cells):
    return f'<row r="{r}">' + "".join(cells) + "</row>"


SHEET1 = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
          '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>'
          + row(1, t("A1", "Tax"), n("B1", 0.2), t("E1", "Sales 2001"))
          + row(2, t("E2", "Item"), t("F2", "Net"), t("G2", "Gross"))
          + row(3, t("A3", "Fee"), n("B3", 5), t("E3", "Pens"), n("F3", 10), f("G3", "F3*(1+$B$1)+B3", 17))
          + row(4, t("E4", "Ink"), n("F4", 20), f("G4", "F4*(1+$B$1)+B3", 29))
          + row(5, t("E5", "Region"), t("F5", "Units"), t("G5", "Share"))
          + row(6, t("E6", "West"), n("F6", 3), f("G6", "F6/SUM(F6:F7)", 0.375))
          + row(7, t("E7", "East"), n("F7", 5), f("G7", "F7/SUM(F6:F7)", 0.625))
          + row(10, t("A10", "All"), f("B10", "COUNT(F3:F7)", 4))
          + "</sheetData></worksheet>")

with zipfile.ZipFile("cut.xlsx", "w", zipfile.ZIP_DEFLATED) as z:
    for name, text in [
        ("[Content_Types].xml", CT), ("_rels/.rels", RELS), ("xl/workbook.xml", WB),
        ("xl/_rels/workbook.xml.rels", WB_RELS), ("xl/worksheets/sheet1.xml", SHEET1),
    ]:
        info = zipfile.ZipInfo(name, date_time=(2026, 11, 30, 0, 0, 0))
        z.writestr(info, text, zipfile.ZIP_DEFLATED)
