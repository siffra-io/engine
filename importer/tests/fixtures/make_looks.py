"""Writes looks.xlsx: cell looks, a wide column and a tall row, data
validation and a comment, for the step 5 test (tests/import.rs).

Run with `python3 make_looks.py` from this folder (needs openpyxl).
"""
from openpyxl import Workbook
from openpyxl.comments import Comment
from openpyxl.styles import Alignment, Border, Font, PatternFill, Side
from openpyxl.worksheet.datavalidation import DataValidation

wb = Workbook()
ws = wb.active
ws.title = "Plan"
rows = [
    ("Item", "Price", "Level", "Count", "Score"),
    ("Pens", 2.5, "Low", 1, 5),
    ("Ink", 4, "High", 2, 6),
    ("Pads", 7, "Low", 3, 7),
]
for r, row in enumerate(rows, start=1):
    for c, value in enumerate(row, start=1):
        ws.cell(r, c, value)
# Exact: bold headings, a solid fill and a strong bottom border, a number
# format, wrapped and centred text.
for c in range(1, 6):
    ws.cell(1, c).font = Font(bold=True)
ws["B1"].fill = PatternFill("solid", fgColor="FFFF00")
ws["B1"].border = Border(bottom=Side(style="medium"))
ws["B2"].number_format = "0.00"
ws["B4"].alignment = Alignment(wrap_text=True, horizontal="center")
# Close: a larger font is Large.
ws["B3"].font = Font(italic=True, size=14)
# Left out: a diagonal border.
ws["A4"].border = Border(diagonal=Side(style="thin"), diagonalDown=True)
ws.column_dimensions["B"].width = 20
ws.row_dimensions[3].height = 30
# Validation: a list, a whole number between limits, and a custom rule
# with a relative reference (left out).
levels = DataValidation(type="list", formula1='"Low,High"', showErrorMessage=True)
levels.add("C2:C4")
counts = DataValidation(
    type="whole", operator="between", formula1="1", formula2="10", showErrorMessage=True
)
counts.add("D2:D4")
scores = DataValidation(type="custom", formula1="E2>0")
scores.add("E2:E4")
for v in (levels, counts, scores):
    ws.add_data_validation(v)
ws["A2"].comment = Comment("Ann:\nCheck the price", "Ann")
wb.save("looks.xlsx")
