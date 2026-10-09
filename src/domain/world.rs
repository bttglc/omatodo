//! Everything the rules need to look at at once: tasks (to-dos, projects, headings) and areas,
//! with lookups for the containment hierarchy.

use std::collections::HashMap;

use super::area::Area;
use super::task::{Kind, Task};

#[derive(Debug, Clone, Default)]
pub struct World {
    pub tasks: Vec<Task>,
    pub areas: Vec<Area>,
    index: HashMap<i64, usize>,
}

impl World {
    pub fn new(tasks: Vec<Task>, areas: Vec<Area>) -> World {
        let index = tasks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
        World { tasks, areas, index }
    }

    pub fn task(&self, id: i64) -> Option<&Task> {
        self.index.get(&id).map(|&i| &self.tasks[i])
    }

    pub fn area(&self, id: i64) -> Option<&Area> {
        self.areas.iter().find(|a| a.id == id)
    }

    /// The project a to-do or heading sits in.
    pub fn project_of(&self, task: &Task) -> Option<&Task> {
        task.project.and_then(|id| self.task(id)).filter(|p| p.kind == Kind::Project)
    }

    /// A task's own area, or its project's.
    pub fn area_of(&self, task: &Task) -> Option<&Area> {
        task.area
            .or_else(|| self.project_of(task).and_then(|p| p.area))
            .and_then(|id| self.area(id))
    }

    /// To-dos of a project (any status), in manual order.
    pub fn children(&self, project: i64) -> Vec<&Task> {
        let mut children: Vec<&Task> =
            self.tasks.iter().filter(|t| t.kind == Kind::Todo && t.project == Some(project)).collect();
        children.sort_by_key(|t| (t.index, t.id));
        children
    }

    /// Headings of a project, in manual order.
    pub fn headings(&self, project: i64) -> Vec<&Task> {
        let mut headings: Vec<&Task> =
            self.tasks.iter().filter(|t| t.kind == Kind::Heading && t.project == Some(project)).collect();
        headings.sort_by_key(|t| (t.index, t.id));
        headings
    }
}
