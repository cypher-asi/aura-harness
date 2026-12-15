use super::*;
use crate::app::context_menu::MenuItem;
use crate::app::{DetailView, SidePanelTab};
use crate::events::{TaskState, TodoState, TodoView, UiCommand, UiEvent};
use tokio::sync::mpsc;

use TaskState::{Completed as C, Failed as F, Running as R};
use TodoState::{Completed as Done, InProgress as Doing, Pending as Todo};

mod support;
use support::*;

mod by_day;
mod like_members;
mod plan_files;
mod plans;
mod requests;
mod rounds;
