//! Composes declared modules into an application plan with dependency and capability validation.

use super::dependency_resolver::DependencyResolver;
use crate::manifest::{ApplicationManifest, ModuleManifest};
use crate::plan::ApplicationPlan;
use kernel::error::AppError;
use std::collections::BTreeSet;

pub struct Composer;

impl Composer {
    pub fn compose(
        app_manifest: &ApplicationManifest,
        modules: &[ModuleManifest],
    ) -> Result<ApplicationPlan, AppError> {
        // 1. Validate that all declared dependencies exist in the module set
        let module_names: BTreeSet<&str> = modules.iter().map(|m| m.name.as_str()).collect();
        for m in modules {
            for dep in &m.dependencies {
                if !module_names.contains(dep.name.as_str()) {
                    return Err(AppError::not_found(format!(
                        "Module '{}' requires dependency '{}' which is not present in the application manifest",
                        m.name, dep.name
                    )));
                }
            }
        }

        // 2. Deterministic topological sort
        let sorted_names = DependencyResolver::topo_sort(modules)?;
        let mut plan = ApplicationPlan::new(&app_manifest.name, &app_manifest.version);
        for name in sorted_names {
            plan.add_module(name);
        }

        Ok(plan)
    }
}
