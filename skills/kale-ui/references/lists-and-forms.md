# Lists, LazyList & Text Editing / Forms

## Virtualized Lists (`List` & `LazyList`)

Backed by native recycling views (`NSCollectionView`, `UICollectionView`, Android `RecyclerView`, `gtk4::ListView`, WinUI virtualized panel).

### Recycling Rules
1. Store list collections as **`Rc<[T]>`** (O(1) clone on `.read()`), never `Vec<T>`.
2. Always read the row's `ReadStoredSignal<I>` **inside reactive closures** (`move || item.read().title`), never eagerly in the row factory.
3. Never store item-specific state (expanded, selected, draft text) in a row-local `ctx.create_signal(...)`; it will travel with the recycled native view to other items. Store it in the model or a map keyed by item ID.

### Prefer `LazyList` for Most Screens
`LazyList` compiles down to a single `List` and supports heterogeneous sections with one-line keyed identity. The builder closure runs **once**; sections update through their signals.

```rust
LazyList::new(|list| {
    list.item(|| {
        Label::new("Tasks")
            .font_size(22.0)
            .font_weight(FontWeight::Bold.into_signal())
            .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
    });

    list.item_when(
        { let tasks = tasks.clone(); move || tasks.read().is_empty() },
        || Label::new("All caught up!").modifier(Modifier::new().paddings(EdgeInsets::all(16))),
    );

    list.items_keyed(
        tasks.clone(),
        |t: &Task| t.id,
        |task: ReadStoredSignal<Task>| {
            Label::new(move || task.read().title)
                .modifier(Modifier::new().paddings(EdgeInsets::symmetric(8, 16)))
        },
    );

    list.items_count(skeleton_count, |idx: ReadStoredSignal<usize>| {
        Label::new(move || format!("Loading row {}", idx.read()))
    });
})
.orientation(ListOrientation::Vertical) // or Horizontal
.state(list_state)
```
Also available on `LazyListBuilder`: `list.items(data, factory)` (uses `PartialEq`) and `list.items_with_comparator(data, factory, comparator)`.

### Homogeneous `List` & `ListComparator`
Use `List::new_with_comparator` when you have a single homogeneous list and want in-place content updates + move animations without `LazyList`:

```rust
struct TaskComparator;
impl ListComparator<Task> for TaskComparator {
    fn is_same_item(&self, a: &Task, b: &Task) -> bool { a.id == b.id }
    fn are_content_the_same(&self, a: &Task, b: &Task) -> bool { a == b }
}

List::new_with_comparator(tasks, |item: ReadStoredSignal<Task>| {
    Label::new(move || item.read().title)
}, TaskComparator)
```

### Scroll Observation & Control (`ListState`)
```rust
let list_state = ListState::new(ctx);
let state_for_btn = list_state.clone();

// Attach to List or LazyList via `.state(list_state)`
// Reactive readers:
// - list_state.first_visible()     -> ReadStoredSignal<usize>
// - list_state.visible_range()     -> ReadStoredSignal<Range<usize>>
// - list_state.scroll_offset()     -> impl Signal<Value = f32> + Clone + 'static
// - list_state.is_scrolling()      -> ReadStoredSignal<bool>
// - list_state.can_scroll_back()   -> ReadStoredSignal<bool>
// - list_state.can_scroll_forward()-> ReadStoredSignal<bool>

// Programmatic scroll (ScrollAlign::Start | Center | End):
state_for_btn.scroll_to(0, ScrollAlign::Start, true);
```
For infinite scroll / pagination, watch `list_state.visible_range()` in an effect and load the next page when `range.end + threshold >= total_len`.

Desktop lists (`AppKit`, `GTK 4`, `WinUI 3`) automatically support arrow-key / `Home` / `End` focus traversal and `Enter` / `Space` row activation.

---

## Text Editing & Forms (`TextEditor`, `TextInput`, `SecureInput`, `FocusHandle`)

`TextEditor` is the single source of truth for text, selection, and active IME composition (all offsets are **UTF-8 byte indices**; backends convert to UTF-16/codepoints internally).

### Creating & Reading `TextEditor`
```rust
let editor = TextEditor::new(ctx, "");
let ed_read = editor.clone();

// Tracked readers (call inside reactive closures/memos/effects):
// - editor.text()              -> String
// - editor.selection()         -> Selection { anchor: usize, focus: usize }
// - editor.composition()       -> Option<Range<usize>>
// - editor.with_state(|s| ...) -> read EditorState without cloning text
```

### Synchronous Edit & Selection Filtering
Filters run synchronously before native edits commit (IME compositions are accepted while marked and filtered as a whole when composition ends).

```rust
let pin = TextEditor::new(ctx, "").with_edit_filter(|state, edit| {
    if edit.text.is_empty() {
        return EditDecision::Accept; // always allow deletions
    }
    let digits: String = edit.text.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return EditDecision::Reject;
    }
    let next_len = state.text.len() - (edit.range.end - edit.range.start) + digits.len();
    if next_len > 6 {
        return EditDecision::Reject;
    }
    if digits != edit.text {
        EditDecision::Replace(Edit::new(edit.range.clone(), digits))
    } else {
        EditDecision::Accept
    }
});
```
Constrain selection with `.with_selection_filter(|state, proposed| ...)`.

### Programmatic Edits
App-side mutations bypass user edit filters and replay to native views as minimal range edits without jumping the caret:
```rust
editor.set_text("Updated");
editor.edit(Edit::insert(0, "Prefix: "));
editor.edit(Edit::delete(0..8));
editor.set_selection(Selection::caret(0));
```

### `TextInput`, `SecureInput` & `FocusHandle`
```rust
let email_focus = FocusHandle::new(ctx);
let pw_focus = FocusHandle::new(ctx);
let is_email_focused: ReadStoredSignal<bool> = email_focus.is_focused();

let next = pw_focus.clone();
TextInput::new(email_editor)
    .placeholder("Email")
    .font_size(16.0)
    .color(Color::Label.into_signal())
    .placeholder_color(Color::SecondaryLabel.into_signal())
    .keyboard_type(KeyboardType::Email) // Default | Email | Number | Decimal | Phone | Url
    .single_line(true)
    .return_key(ReturnKey::Next, move || next.request_focus())
    .focus(email_focus)
    .enabled(true)
    .read_only(false)

SecureInput::new(password_editor)
    .placeholder("Password")
    .focus(pw_focus)
    .return_key(ReturnKey::Done, move || submit())

// Dismiss focus:
pw_focus.blur();
```
Inside a `ThemeProvider`, unset `color` and `placeholder_color` inherit `theme.colors.text_primary` and `theme.colors.text_secondary` without disturbing focus, selection, or IME composition.
