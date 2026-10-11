//! Everything the rules need to look at at once: tasks (to-dos, projects, headings) and areas,
//! with lookups for the containment hierarchy.

use std::collections::HashMap;

use super::area::Area;
use super::tag::{ChecklistItem, Tag};
use super::task::{Kind, Task};

#[derive(Debug, Clone, Default)]
pub struct World {
    pub tasks: Vec<Task>,
    pub areas: Vec<Area>,
    pub tags: Vec<Tag>,
    index: HashMap<i64, usize>,
    task_tags: HashMap<i64, Vec<i64>>,
    checklists: HashMap<i64, Vec<ChecklistItem>>,
}

impl World {
    pub fn new(tasks: Vec<Task>, areas: Vec<Area>) -> World {
        let index = tasks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
        World { tasks, areas, index, ..World::default() }
    }

    /// Adds tags and (task, tag) links.
    pub fn with_tags(mut self, tags: Vec<Tag>, links: Vec<(i64, i64)>) -> World {
        for (task, tag) in links {
            self.task_tags.entry(task).or_default().push(tag);
        }
        self.tags = tags;
        self
    }

    pub fn with_checklists(mut self, items: Vec<ChecklistItem>) -> World {
        for item in items {
            self.checklists.entry(item.task_id).or_default().push(item);
        }
        for list in self.checklists.values_mut() {
            list.sort_by_key(|i| (i.index, i.uid.clone()));
        }
        self
    }

    pub fn tag(&self, id: i64) -> Option<&Tag> {
        self.tags.iter().find(|t| t.id == id)
    }

    /// A task's own tags, in tag order.
    pub fn tags_of(&self, task: i64) -> Vec<&Tag> {
        let ids = self.task_tags.get(&task).map(Vec::as_slice).unwrap_or(&[]);
        let mut tags: Vec<&Tag> = ids.iter().filter_map(|id| self.tag(*id)).collect();
        tags.sort_by_key(|t| (t.index, t.uid.clone()));
        tags
    }

    /// Whether a task carries the tag itself or through its project.
    pub fn has_tag(&self, task: &Task, tag: i64) -> bool {
        let own = |id: i64| self.task_tags.get(&id).is_some_and(|tags| tags.contains(&tag));
        own(task.id) || self.project_of(task).is_some_and(|p| own(p.id))
    }

    pub fn checklist(&self, task: i64) -> Vec<&ChecklistItem> {
        self.checklists.get(&task).map(|items| items.iter().collect()).unwrap_or_default()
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

    /// To-dos of a project (any status), in manual order. Hidden repeat templates are not to-dos.
    pub fn children(&self, project: i64) -> Vec<&Task> {
        let mut children: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|t| t.kind == Kind::Todo && !t.is_template() && t.project == Some(project))
            .collect();
        children.sort_by_key(|t| (t.index, t.created, t.uid.clone()));
        children
    }

    /// Headings of a project, in manual order.
    pub fn headings(&self, project: i64) -> Vec<&Task> {
        let mut headings: Vec<&Task> =
            self.tasks.iter().filter(|t| t.kind == Kind::Heading && t.project == Some(project)).collect();
        headings.sort_by_key(|t| (t.index, t.created, t.uid.clone()));
        headings
    }
}
