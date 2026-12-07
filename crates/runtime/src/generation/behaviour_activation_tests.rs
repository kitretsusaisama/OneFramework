#[cfg(test)]
mod activation_tests {
    use super::super::*;
    use crate::routing::RadixRouter;

    fn behaviour() -> ResolvedBehaviour {
        ResolvedBehaviour::new(RadixRouter::new())
    }

    #[test]
    fn unconfigured_activation_leaves_the_gate_inactive() {
        let behaviour = behaviour();
        assert!(!behaviour.activation_configured());
        assert!(
            behaviour.module_enabled("anything"),
            "a generation that never resolved activation must keep serving"
        );
    }

    #[test]
    fn configured_activation_enables_only_the_listed_modules() {
        let behaviour = behaviour().with_enabled_modules(["billing", "clinic"]);
        assert!(behaviour.activation_configured());
        assert!(behaviour.module_enabled("billing"));
        assert!(behaviour.module_enabled("clinic"));
        assert!(
            !behaviour.module_enabled("patients"),
            "an unlisted module is disabled once activation is configured"
        );
    }

    #[test]
    fn configured_activation_with_no_modules_disables_everything() {
        let behaviour = behaviour().with_enabled_modules(Vec::<String>::new());
        assert!(behaviour.activation_configured());
        assert!(
            !behaviour.module_enabled("billing"),
            "an operator who enables zero modules must not be treated as unconfigured"
        );
    }

    #[test]
    fn an_explicit_false_disables_the_module() {
        let behaviour = behaviour().with_module("billing", false);
        assert!(behaviour.activation_configured());
        assert!(!behaviour.module_enabled("billing"));
    }
}
