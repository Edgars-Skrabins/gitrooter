use slint::{Model, VecModel};

pub fn sync_model<T: Clone + PartialEq + 'static>(model: &VecModel<T>, items: Vec<T>) {
    if model.row_count() != items.len() {
        model.set_vec(items);
        return;
    }
    for (index, item) in items.into_iter().enumerate() {
        if model.row_data(index).as_ref() != Some(&item) {
            model.set_row_data(index, item);
        }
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
        sync_model(&model, vec![7]);
        assert_eq!(rows(&model), [7]);
        sync_model(&model, Vec::new());
        assert!(rows(&model).is_empty());
    }
}
