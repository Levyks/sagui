use slotmap::new_key_type;

new_key_type! {
    /// Generational handle to a widget node in the UI tree.
    pub struct NodeId;

    /// Generational handle to a reactive signal in the runtime arena.
    pub struct SignalId;

    /// Generational handle to a reactive ownership scope (disposed on unmount).
    pub struct ScopeId;
}
