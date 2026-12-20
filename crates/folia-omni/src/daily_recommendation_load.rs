use serde_json::Value;

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct DailyRecommendationModeState{pub mode:String,pub style_selection:Option<Value>}

impl Default for DailyRecommendationModeState{fn default()->Self{Self{mode:"default".into(),style_selection:None}}}

pub enum DailyRecommendationChoice{Style,Default}

/// Chooses the single upstream request. The async omni calls themselves are host work; this state machine
/// performs the exact pre-request clear and post-answer selection write around them.
pub fn choose_daily_recommendation_load(mode:&str,daily_style_recommendations:bool)->DailyRecommendationChoice{
    if mode=="style"&&daily_style_recommendations{DailyRecommendationChoice::Style}else{DailyRecommendationChoice::Default}
}

impl DailyRecommendationModeState{
    pub fn note_style_selection(&mut self,selection:Option<Value>){
        if self.style_selection!=selection{self.style_selection=selection}
    }
    pub fn begin_preferred_load(&mut self,daily_style_recommendations:bool)->DailyRecommendationChoice{
        let choice=choose_daily_recommendation_load(&self.mode,daily_style_recommendations);
        if matches!(choice,DailyRecommendationChoice::Style){self.note_style_selection(None)}
        choice
    }
    pub fn finish_style_load(&mut self,selection:Option<Value>){self.note_style_selection(selection)}
}
