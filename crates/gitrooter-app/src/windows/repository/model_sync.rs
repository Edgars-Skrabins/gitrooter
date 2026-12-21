use slint::{Model, VecModel};

pub fn sync_model<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    let shared = model.row_count().min(rows.len());
    for (index, row) in rows.iter().enumerate().take(shared) {
        if model.row_data(index).as_ref() != Some(row) {
            model.set_row_data(index, row.clone());
        }
    }
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
    for row in rows.into_iter().skip(shared) {
        model.push(row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(model: &VecModel<i32>) -> Vec<i32> {
        model.iter().collect()
    }

    #[test]
    fn updates_rows_in_place_or_replaces_them() {
        let model = VecModel::from(vec![1, 2, 3]);
        sync_model(&model, vec![1, 5, 3]);
        assert_eq!(rows(&model), [1, 5, 3]);
        sync_model(&model, vec![1, 5, 3, 4]);
        assert_eq!(rows(&model), [1, 5, 3, 4]);
        sync_model(&model, vec![7]);
        assert_eq!(rows(&model), [7]);
        sync_model(&model, Vec::new());
        assert!(rows(&model).is_empty());
    }
}
