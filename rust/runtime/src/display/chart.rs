use super::{Command, Step};
use crate::access::named;
use crate::layout::page::PageLayout;
use crate::layout::tree::Kind;
use crate::model::Value;
use crate::session::Session;
use crate::values::{Error, Result, Values};
use loom_charts::{ChartData, ChartKind};

pub struct ChartSource<'a> {
    values: Values<'a>,
    pub kind: ChartKind,
    pub axis: &'a [Value],
    pub series: &'a [Value],
    pub options: Value,
    pub range: Value,
    pub visible: Value,
}

pub struct ChartSeriesStyle<'a> {
    pub id: String,
    pub name: String,
    pub color: Value,
    pub dark_color: Value,
    pub samples: &'a [Value],
}

fn list(values: Values<'_>, value: Value) -> Result<&[Value]> {
    match value {
        Value::List(range) => values.list(range),
        _ => Ok(&[]),
    }
}

fn text(values: Values<'_>, value: Value) -> Result<Option<&str>> {
    match value {
        Value::String(id) => values.string(id).map(Some),
        _ => Ok(None),
    }
}

impl Command {
    pub fn chart<'a>(
        &self,
        session: &'a Session<'_>,
        layout: &PageLayout,
    ) -> Result<Option<ChartSource<'a>>> {
        let Step::Control {
            kind: kind @ (Kind::Chart | Kind::ChartPreview | Kind::ChartLegend),
            ..
        } = self.step
        else {
            return Ok(None);
        };
        let instance = session
            .instances()
            .get(self.instance as usize)
            .ok_or(Error::InvalidReference)?;
        if instance.kind != kind as u8
            || layout.element(self.instance as usize) != Some(self.element)
        {
            return Err(Error::InvalidReference);
        }
        let properties = instance
            .properties
            .slice(session.properties())
            .ok_or(Error::InvalidReference)?;
        let get = |key| {
            properties
                .iter()
                .rev()
                .find(|p| p.key == key)
                .map_or(Value::Null, |p| p.value)
        };
        let values = session.values();
        let series = list(values, get(207))?;
        Ok(Some(ChartSource {
            values,
            kind: ChartKind::parse(text(values, get(206))?.unwrap_or("line")),
            axis: list(values, get(208))?,
            series: &series[..series.len().min(ChartData::SERIES_LIMIT)],
            range: get(209),
            visible: get(210),
            options: get(211),
        }))
    }
}

impl<'a> ChartSource<'a> {
    pub fn series_style(&self, index: usize) -> Result<Option<ChartSeriesStyle<'a>>> {
        let Some(&record @ Value::Record(_)) = self.series.get(index) else {
            return Ok(None);
        };
        let get = |key| named(self.values, record, key).map(|v| v.unwrap_or(Value::Null));
        let id = text(self.values, get("id")?)?.map_or_else(|| format!("y{index}"), str::to_owned);
        let name = text(self.values, get("name")?)?
            .or(text(self.values, get("title")?)?)
            .unwrap_or(&id)
            .to_owned();
        Ok(Some(ChartSeriesStyle {
            id,
            name,
            color: get("color")?,
            dark_color: get("darkColor")?,
            samples: list(self.values, get("values")?)?,
        }))
    }

    pub fn data(&self, max_samples: usize) -> Result<ChartData> {
        let mut styles = Vec::new();
        for index in 0..self.series.len() {
            if let Some(style) = self.series_style(index)? {
                styles.push(style);
            }
        }
        let count = if self.axis.is_empty() {
            styles.iter().map(|s| s.samples.len()).max().unwrap_or(0)
        } else {
            self.axis.len()
        };
        if count
            .checked_mul(styles.len() + 1)
            .is_none_or(|n| n > max_samples)
        {
            return Err(Error::Limit("prepared chart samples"));
        }
        let number = |&v: &Value| self.values.double(v).unwrap_or(0.);
        let x = self.axis.iter().map(number).collect();
        let series = styles
            .into_iter()
            .map(|s| (s.id, s.samples.iter().take(count).map(number).collect()))
            .collect();
        Ok(ChartData::from_samples(x, series))
    }
}

pub struct ChartSelection {
    pub range: loom_charts::Span,
    pub visible: Vec<bool>,
    pub dual_axis: bool,
}

impl ChartSource<'_> {
    pub fn selection(&self, data: &ChartData) -> Result<ChartSelection> {
        let mut base = self.options;
        let mut options = Vec::new();
        while matches!(base, Value::Record(_)) {
            if options.len() == crate::values::VALUE_DEPTH {
                return Err(Error::Limit("chart options depth"));
            }
            options.push(base);
            base = named(self.values, base, "_base")?.unwrap_or(Value::Null);
        }
        let mut minimum = 0.05;
        let mut dual_axis = false;
        for options in options.into_iter().rev() {
            if let Some(value) = named(self.values, options, "minRange")?
                && let Some(n) = self.values.double(value).filter(|n| n.is_finite())
            {
                minimum = n.clamp(0.005, 1.);
            }
            if let Some(value) = named(self.values, options, "dualAxis")? {
                dual_axis = self.values.truth(value)?;
            }
        }
        let bound = |keys: [&str; 3]| -> Result<Option<f64>> {
            for key in keys {
                if let Some(value) = named(self.values, self.range, key)? {
                    return Ok(self.values.double(value));
                }
            }
            Ok(None)
        };
        let (low, high) = match list(self.values, self.range)? {
            [low, high, ..] => (self.values.double(*low), self.values.double(*high)),
            _ => (
                bound(["lower", "min", "start"])?,
                bound(["upper", "max", "end"])?,
            ),
        };
        let range = loom_charts::clamped_range(low.unwrap_or(0.), high.unwrap_or(1.), minimum);
        let series = data.series();
        let mut visible = vec![true; series.len()];
        match self.visible {
            Value::List(table) => {
                let items = self.values.list(table)?;
                if matches!(items.first(), Some(Value::Bool(_))) {
                    for (slot, &value) in visible.iter_mut().zip(items) {
                        *slot = self.values.truth(value)?;
                    }
                } else if !items.is_empty() {
                    let mut ids = std::collections::HashSet::new();
                    for &value in items {
                        if let Some(id) = text(self.values, value)? {
                            ids.insert(id);
                        }
                    }
                    for (slot, s) in visible.iter_mut().zip(series) {
                        *slot = ids.contains(s.name());
                    }
                    if !visible.contains(&true) {
                        visible.fill(true);
                    }
                }
            }
            Value::Record(_) => {
                for (slot, s) in visible.iter_mut().zip(series) {
                    if let Some(value) = named(self.values, self.visible, s.name())? {
                        *slot = self.values.truth(value)?;
                    }
                }
                if !visible.contains(&true) {
                    visible.fill(true);
                }
            }
            _ => {}
        }
        Ok(ChartSelection {
            range,
            visible,
            dual_axis,
        })
    }
}

impl ChartSelection {
    pub fn y_range(
        &self,
        data: &ChartData,
        kind: ChartKind,
        weights: Option<&[f64]>,
    ) -> std::result::Result<(loom_charts::Span, Option<loom_charts::Span>), loom_charts::Error>
    {
        let window = loom_charts::scale_window(data.x(), self.range, data.leading_interval(kind));
        loom_charts::y_range(data, kind, &self.visible, weights, window, self.dual_axis)
    }

    pub fn pie(
        &self,
        data: &ChartData,
        weights: Option<&[f64]>,
        selected: Option<usize>,
    ) -> Vec<loom_charts::PieSlice> {
        loom_charts::pie_slices(data, &self.visible, weights, self.range, selected)
    }
}
