"""Writes small.xlsx: a hand-made workbook for the importer's tests.

Run with `python3 make_small.py` from this folder. The XML is written by
hand so the file holds what Excel writes and openpyxl can't: a shared
formula whose anchor cell is not the top-left of its range, and saved
results for every formula.
"""
import zipfile

CT = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>
</Types>"""
RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"""
WB = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="Sales" sheetId="1" r:id="rId1"/><sheet name="RATES" sheetId="2" r:id="rId2"/></sheets>
<definedNames><definedName name="TaxRate">RATES!$B$1</definedName></definedNames>
</workbook>"""
WB_RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/>
<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/>
</Relationships>"""
STRINGS = ["Item", "Price", "Qty", "Total", "Pens", "Ink", "Paper", "Sum", "Rate"]
SST = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
       '<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
       + "".join(f"<si><t>{s}</t></si>" for s in STRINGS) + "</sst>")


def s(ref, text):
    return f'<c r="{ref}" t="s"><v>{STRINGS.index(text)}</v></c>'


def n(ref, value):
    return f'<c r="{ref}"><v>{value}</v></c>'


def f(ref, formula, value):
    return f'<c r="{ref}"><f>{formula}</f><v>{value}</v></c>'


SHEET1 = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
          '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>'
          '<row r="1">' + s("A1", "Item") + s("B1", "Price") + s("C1", "Qty") + s("D1", "Total") + "</row>"
          # D2:D4 is one shared formula whose anchor is D3, not D2.
          '<row r="2">' + s("A2", "Pens") + n("B2", 2) + n("C2", 10)
          + '<c r="D2"><f t="shared" si="0"/><v>20</v></c></row>'
          '<row r="3">' + s("A3", "Ink") + n("B3", 5) + n("C3", 3)
          + '<c r="D3"><f t="shared" ref="D2:D4" si="0">B3*C3</f><v>15</v></c></row>'
          '<row r="4">' + s("A4", "Paper") + n("B4", 1.5) + n("C4", 4)
          + '<c r="D4"><f t="shared" si="0"/><v>6</v></c></row>'
          '<row r="6">' + s("A6", "Sum") + f("D6", "SUM(D2:D4)", 41) + "</row>"
          '<row r="8">' + f("B8", "RATES!B1*2", 1) + f("C8", "[1]Other!A1", 7) + "</row>"
          "</sheetData></worksheet>")
SHEET2 = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
          '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>'
          '<row r="1">' + s("A1", "Rate") + n("B1", 0.5) + "</row>"
          "</sheetData></worksheet>")

with zipfile.ZipFile("small.xlsx", "w", zipfile.ZIP_DEFLATED) as z:
    for name, text in [
        ("[Content_Types].xml", CT), ("_rels/.rels", RELS), ("xl/workbook.xml", WB),
        ("xl/_rels/workbook.xml.rels", WB_RELS), ("xl/sharedStrings.xml", SST),
        ("xl/worksheets/sheet1.xml", SHEET1), ("xl/worksheets/sheet2.xml", SHEET2),
    ]:
        # A fixed date, so the file is the same each time it is made.
        info = zipfile.ZipInfo(name, date_time=(2026, 11, 30, 0, 0, 0))
        z.writestr(info, text, zipfile.ZIP_DEFLATED)
