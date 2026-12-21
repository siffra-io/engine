use super::recalc::Sheet;
use crate::kinds::ErrorKind;
use crate::shapes::shaped;

#[test]
fn na_records_its_origin_and_propagation_preserves_it() {
    let mut sheet = Sheet::new();
    sheet.functions = shaped();
    sheet.put("A1", "=NA()");
    sheet.put("B1", "=A1+1");
    assert!(sheet.recalc().done);

    let origin = sheet.at("A1");
    for at in ["A1", "B1"] {
        let error = sheet.error(at);
        assert_eq!(error.kind, ErrorKind::NotAvailable);
        assert_eq!(error.origin.as_ref(), Some(&origin));
    }
}
