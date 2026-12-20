use folia_omni::{RemoteTransitionCueCallback,RemoteTransitionFeed};
use serde_json::{Value,json};
use std::sync::atomic::{AtomicBool,AtomicU64,Ordering};
use std::sync::{Arc,Mutex};

#[test]
fn host_feed_preserves_upstream_subscription_order_and_disposal(){
 let can_publish=Arc::new(AtomicBool::new(true));
 let can_calls=Arc::new(AtomicU64::new(0));
 let now_calls=Arc::new(AtomicU64::new(0));
 let disposed=Arc::new(AtomicBool::new(false));
 let callback_slot=Arc::new(Mutex::new(None::<RemoteTransitionCueCallback>));

 let can_state=Arc::clone(&can_publish);
 let can_count=Arc::clone(&can_calls);
 let now_count=Arc::clone(&now_calls);
 let slot_for_subscribe=Arc::clone(&callback_slot);
 let disposed_for_unsubscribe=Arc::clone(&disposed);
 let mut feed=RemoteTransitionFeed::connect(
  move||{can_count.fetch_add(1,Ordering::SeqCst);can_state.load(Ordering::SeqCst)},
  move||{now_count.fetch_add(1,Ordering::SeqCst);1234.0},
  move|callback|{
   *slot_for_subscribe.lock().unwrap()=Some(callback);
   move||disposed_for_unsubscribe.store(true,Ordering::SeqCst)
  },
 );

 assert_eq!(feed.read(),Value::Null);
 assert_eq!(can_calls.load(Ordering::SeqCst),1);

 let announce=|cue:Option<Value>|{
  let mut guard=callback_slot.lock().unwrap();
  guard.as_mut().unwrap()(cue);
 };
 announce(Some(json!({"seconds":8.0,"crossover":true,"preview":true})));
 assert_eq!(feed.read(),Value::Null);
 assert_eq!(can_calls.load(Ordering::SeqCst),2,"preview cues must not interrogate publication themselves");
 assert_eq!(now_calls.load(Ordering::SeqCst),0);

 announce(Some(json!({"seconds":8.0,"crossover":true})));
 assert_eq!(can_calls.load(Ordering::SeqCst),3);
 assert_eq!(now_calls.load(Ordering::SeqCst),1);
 assert_eq!(feed.read(),json!({"startedAtMs":1234.0,"durationSec":8.0,"crossover":true}));

 can_publish.store(false,Ordering::SeqCst);
 assert_eq!(feed.read(),Value::Null);
 can_publish.store(true,Ordering::SeqCst);
 assert_ne!(feed.read(),Value::Null,"the latest cue is retained while publication is off");

 let before=can_calls.load(Ordering::SeqCst);
 announce(None);
 assert_eq!(can_calls.load(Ordering::SeqCst),before,"null clears without consulting publication");
 assert_eq!(now_calls.load(Ordering::SeqCst),1);
 assert_eq!(feed.read(),Value::Null);

 feed.dispose();
 assert!(disposed.load(Ordering::SeqCst));
 feed.dispose();
 assert!(disposed.load(Ordering::SeqCst));
}
